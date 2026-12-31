//! What a log says, folded: the rows, the slots' sequences, the writers'
//! streams and the last writer time. The plain model keeps one of these for
//! what a copy applied, and builds another for the log end it judges on.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::num::ix;
use crate::words::{slot_of, EndItem, TableItem, Version, CONFLICT, DONE};

use super::record::{read, Item, What};
use super::tree::{key_out, read_at, remove_at, value_out, write_at, Tree};

/// A key as its steps.
pub type Steps = Vec<Vec<u8>>;

/// A key ever written: its version, and its value while its row is there.
#[derive(Clone, Debug)]
pub struct Row {
    pub version: Version,
    pub value: Option<Tree>,
}

/// An answer as the stream table keeps it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Said {
    pub code: u8,
    pub version: Option<Version>,
    pub current: Option<Version>,
    pub skipped: bool,
}

/// What the stream table keeps for a call's number: a copy of a taken call
/// that comes again is told `skipped`.
pub const CALL_SAID: Said = Said { code: DONE, version: None, current: None, skipped: true };

/// One writer's stream in one slot: the high mark, and each kept answer
/// with the index of the entry that holds it, 0 for the open batch.
#[derive(Clone, Debug, Default)]
pub struct Line {
    pub mark: u64,
    pub said: BTreeMap<u64, (Said, u64)>,
}

/// A record that moved its row's version. What a take tells of the row is
/// folded from these.
#[derive(Clone, Debug)]
pub struct Moved {
    pub key: Vec<u8>,
    /// The row's version after the record, and whether the row is there.
    pub version: Version,
    pub here: bool,
    /// The record was a remove, of the row or of a field.
    pub remove: bool,
    /// The record left the row's value as it was.
    pub same: bool,
}

#[derive(Clone, Debug, Default)]
pub struct State {
    pub rows: BTreeMap<Steps, Row>,
    pub seqs: [u64; 2],
    pub lines: BTreeMap<(u32, u64), Line>,
    pub time: u64,
    /// How many records are folded in.
    pub records: u64,
}

impl State {
    /// Folds one entry's data in, and gives each record that moved its row's
    /// version.
    pub fn entry(&mut self, index: u64, data: &[u8]) -> Vec<Moved> {
        // A new term's own entry holds nothing.
        if data.is_empty() {
            return Vec::new();
        }
        let (time, items) = read(data);
        self.time = self.time.max(time);
        items.iter().filter_map(|it| self.fold(it, index)).collect()
    }

    /// Folds one record in, which entry `index` holds.
    pub fn fold(&mut self, it: &Item, index: u64) -> Option<Moved> {
        let slot = slot_of(&it.key[0]);
        let n = &it.numbers;
        self.records += 1;
        self.seqs[ix(slot)] = self.seqs[ix(slot)].max(it.seq);
        let before = self.version(&it.key).unwrap_or_default();
        let (at, bare) = (Version { epoch: 0, seq: it.seq }, Said::default());
        let said = match it.what {
            What::Change { .. } => Said { version: Some(at), ..bare },
            What::Nothing => Said { version: Some(before), ..bare },
            What::Call => CALL_SAID,
            What::Refused(code) => Said { code, current: (code == CONFLICT).then_some(before), ..bare },
        };
        let line = self.lines.entry((slot, n.stream)).or_default();
        line.mark = line.mark.max(n.number);
        line.said.retain(|k, _| *k >= n.floor);
        line.said.insert(n.number, (said, index));
        let What::Change { path, value } = &it.what else { return None };
        self.change(&it.key, path, value.as_ref(), at)
    }

    /// Folds one change of a row in, at version `at`. A change below a row
    /// that is not there, and a remove of one, moves nothing.
    fn change(&mut self, key: &Steps, path: &[Vec<u8>], value: Option<&Tree>, at: Version) -> Option<Moved> {
        let had = self.rows.get(key).and_then(|r| r.value.clone());
        let left = match (path.is_empty(), value, had.clone()) {
            (true, Some(v), _) => Some(v.clone()),
            (_, _, None) => return None,
            (true, None, _) => None,
            (false, Some(v), Some(mut t)) => {
                write_at(&mut t, path, v.clone());
                Some(t)
            }
            (false, None, Some(mut t)) => {
                remove_at(&mut t, path);
                Some(t)
            }
        };
        // By `Object.is` (SHAPES 10.6): a set of the value there already, or
        // a remove of a field that is not there.
        let same = match (&had, value) {
            (Some(t), Some(v)) => read_at(t, path).unwrap_or(Tree::Undefined).same(v),
            (Some(_), None) => had == left,
            (None, _) => false,
        };
        let (here, remove) = (left.is_some(), value.is_none());
        self.rows.insert(key.clone(), Row { version: at, value: left });
        Some(Moved { key: key_out(key), version: at, here, remove, same })
    }

    /// A key's version, if it was ever written.
    pub fn version(&self, key: &Steps) -> Option<Version> {
        self.rows.get(key).map(|r| r.version)
    }

    /// Each row there, by its key's bytes: its version and its value's bytes.
    pub fn shown(&self) -> Vec<(Vec<u8>, Version, Vec<u8>)> {
        let there = |(k, r): (&Steps, &Row)| Some((key_out(k), r.version, value_out(r.value.as_ref()?)));
        let mut rows: Vec<_> = self.rows.iter().filter_map(there).collect();
        rows.sort();
        rows
    }

    /// The slots' sequences, the stream table and the writer time, in order.
    pub fn table(&self) -> Vec<TableItem> {
        let mut out: Vec<_> = (0..).zip(self.seqs).map(|(slot, seq)| TableItem::Seq { slot, seq }).collect();
        for (&(slot, stream), line) in &self.lines {
            out.push(TableItem::Mark { slot, stream, mark: line.mark });
            for (&number, &(Said { code, version, current, .. }, index)) in &line.said {
                out.push(TableItem::Kept { slot, stream, number, code, version, current, index });
            }
        }
        out.push(TableItem::Time(self.time));
        out.sort();
        out
    }

    /// The same of a log end, with its keys: each one's version, whether its
    /// row is there, and whether it has none in `applied`.
    pub fn end(&self, applied: &State) -> Vec<EndItem> {
        let row = |(k, r): (&Steps, &Row)| EndItem::Row {
            key: key_out(k),
            version: r.version,
            here: r.value.is_some(),
            overlay: !applied.rows.contains_key(k),
        };
        let mut out: Vec<_> = self.rows.iter().map(row).chain(self.table()).collect();
        out.sort();
        out
    }
}

/// The mistakes planted in the model, by their numbers in spec/STEPS.md 6.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wrong {
    /// 1. A call that has moved is not a clash.
    Unchecked,
    /// 2. A new row marks no call.
    NewRow,
    /// 3. A refusal is taken without the check.
    Refusal,
    /// 4. An answer leaves before its log end has committed.
    Early,
    /// 5. A step goes on, though the end of the one before it did not stand.
    GoesOn,
    /// 6. A look's writes stay.
    Stay,
    /// 7. An end of an earlier term is taken.
    Late,
    /// 8. A dropped batch marks no call.
    Dropped,
    /// 9. A try starts with the mark of the one before.
    Marked,
    /// 10. A read shows the log end without the step's writes.
    Behind,
    /// Of a checked write (spec/RULES.md 5): 1. it lands though its row moved
    /// after its check saw it.
    Blind,
    /// 2. It lands by what was said behind one that was refused.
    Past,
    /// 3. A copy of one that has landed lands too.
    Twice,
    /// 4. An end of an earlier term is taken.
    Stale,
    /// 5. The check sees the rows as applied, not the log end's.
    Applied,
    /// 6. A refusal leaves before what it read has committed.
    Soon,
}
