//! What the journal's thread keeps of each group as its rows go by: the
//! offsets a cut row names (SHAPES 6.5, "last offset kept"), and when its
//! rows are next to be saved (spec/DISK.md 2.7).

use std::collections::{BTreeMap, VecDeque};

use kernel::{Row, RowBody};
use wire::journal::last_offset;
use wire::tape::Group;

use crate::hold::Log;
use crate::seen::Seen;

/// How many log files a take may read for a group past its saved rows, this
/// start's own counted, before its rows are saved at once (spec/DISK.md 2.7).
const FILES: usize = 8;

/// One group's record offsets, for a cut row's field 1: the last offset
/// through the entry at the group's commit (or the highest entry kept at
/// or below it), and through each entry above it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Kept {
    /// The highest entry at or below the commit that is known, and the last
    /// offset through it.
    base: (u64, u64),
    /// The entries above it: index, last offset through it.
    above: VecDeque<(u64, u64)>,
    /// Whether a row held an entry with a batch: the group's first entry
    /// is held (spec/HEAL.md 2.3, `Held`).
    batch: bool,
    /// Whether a row came since its rows were last to be saved ([`Due`]).
    line: bool,
    /// Whether they are to be saved at its first row: a take read many files
    /// for it.
    soon: bool,
}

impl Kept {
    /// Those of saved rows that stand at entry `index`, whose last offset is
    /// `offset`.
    pub(crate) fn of(index: u64, offset: u64) -> Kept {
        Kept { base: (index, offset), batch: offset != 0, ..Kept::default() }
    }

    /// Whether the group's first entry is held.
    pub(crate) const fn first(&self) -> bool {
        self.batch
    }

    /// Takes in one row, as written or read.
    pub(crate) fn see(&mut self, row: &RowBody) {
        match row {
            RowBody::Entry { index, batch, .. } => self.entry(*index, batch),
            RowBody::Member { index, .. } => self.entry(*index, &[]),
            RowBody::Cut { from } => self.above.retain(|(i, _)| i < from),
            RowBody::Hard { commit, .. } => {
                while self.above.front().is_some_and(|(i, _)| i <= commit) {
                    if let Some(e) = self.above.pop_front() {
                        self.base = e;
                    }
                }
            }
        }
    }

    /// The last offset through entry `index`.
    fn through(&self, index: u64) -> u64 {
        self.above.iter().rev().find(|(i, _)| *i <= index).map_or(self.base.1, |(_, o)| *o)
    }

    /// Entry `index`, of `batch`, empty for Raft's own entry or a member
    /// change: it replaces the entries from its index up. One at or below
    /// the base is a saved row's log again.
    fn entry(&mut self, index: u64, batch: &[u8]) {
        self.batch |= !batch.is_empty();
        if index <= self.base.0 {
            return;
        }
        let before = self.through(index.saturating_sub(1));
        self.above.retain(|(i, _)| *i < index);
        self.above.push_back((index, last_offset(batch).unwrap_or(before)));
    }
}

/// Each group's offsets: SHAPES 5.3's last record offset through each
/// entry the journal holds above the commit, kept as rows go by, so a cut
/// row's "last offset kept" is worked out from the batches.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offsets(BTreeMap<([u8; 16], u16), Kept>);

impl Offsets {
    /// Those of the groups of `o` in place of these.
    pub(crate) fn join(&mut self, o: Offsets) {
        self.0.extend(o.0);
    }

    /// Those of the groups of `logs`, just taken.
    pub(crate) fn of<'a>(logs: impl IntoIterator<Item = &'a Log>) -> Offsets {
        let each = |log: &Log| {
            let Seen { group, kept, .. } = log.seen.clone()?;
            Some(((group.resource, group.group), Kept { soon: log.past(false).len() > FILES, ..kept }))
        };
        Offsets(logs.into_iter().filter_map(each).collect())
    }

    /// The resource ids of the groups whose rows were taken, rising, each
    /// once: those a dir holds an id for (spec/HEAL.md 2.13).
    #[must_use]
    pub fn resources(&self) -> Vec<[u8; 16]> {
        let mut ids: Vec<[u8; 16]> = self.0.keys().map(|k| k.0).collect();
        ids.dedup();
        ids
    }

    /// What the journal holds of resource `id`'s home group (spec/HEAL.md
    /// 2.3, "What the journal holds of a group").
    #[must_use]
    pub fn home(&self, id: [u8; 16]) -> kernel::found::Held {
        match self.0.get(&(id, 0)) {
            None => kernel::found::Held::Nothing,
            Some(k) if k.batch => kernel::found::Held::First,
            Some(_) => kernel::found::Held::Copy,
        }
    }

    /// A cut from `from`: the last offset kept and the last index kept.
    #[must_use]
    pub fn cut(&self, group: &Group, from: u64) -> (u64, u64) {
        let index = from.saturating_sub(1);
        let offset = self.0.get(&(group.resource, group.group)).map_or(0, |k| k.through(index));
        (offset, index)
    }

    /// Takes in one row, as written or read: whether it is its group's first
    /// since its rows were last to be saved, and then whether they are to be
    /// saved at once.
    pub fn see(&mut self, row: &Row) -> Option<bool> {
        let k = self.0.entry((row.group.resource, row.group.group)).or_default();
        let first = !std::mem::replace(&mut k.line, true);
        k.see(&row.body);
        first.then(|| std::mem::take(&mut k.soon))
    }

    /// `group`'s rows are to be saved: its next row is its first since.
    pub(crate) fn save(&mut self, group: &Group) {
        if let Some(k) = self.0.get_mut(&(group.resource, group.group)) {
            k.line = false;
        }
    }
}

/// When each group's rows are saved (spec/DISK.md 2.7).
#[derive(Debug, Default)]
pub(crate) struct Due {
    /// The bytes of the rows written so far.
    pub(crate) logged: u64,
    /// The groups with a row written since they were last to be saved, the
    /// first such row's before the next's: how much was logged before it,
    /// none for a group to be saved at once, the group, and its thread.
    waits: VecDeque<(Option<u64>, Group, u64)>,
}

impl Due {
    /// The groups of `o` were just taken: what they waited for is over.
    pub(crate) fn forget(&mut self, o: &Offsets) {
        self.waits.retain(|(_, g, _)| !o.0.contains_key(&(g.resource, g.group)));
    }

    /// `group`'s first row since it was last to be saved is written.
    pub(crate) fn begin(&mut self, group: Group, thread: u64, soon: bool) {
        match soon {
            true => self.waits.push_front((None, group, thread)),
            false => self.waits.push_back((Some(self.logged), group, thread)),
        }
    }

    /// The next group to save, and its thread: one to be saved at once, or
    /// whose first row has `after` bytes logged after it.
    pub(crate) fn next(&mut self, after: u64) -> Option<(Group, u64)> {
        let (from, ..) = self.waits.front()?;
        if from.is_some_and(|from| self.logged - from < after) {
            return None;
        }
        self.waits.pop_front().map(|(_, group, thread)| (group, thread))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const G: Group = Group { resource: [1; 16], group: 0 };

    fn batch(base: u64, count: u32) -> Vec<u8> {
        let mut b = vec![0u8; 55];
        b[30..38].copy_from_slice(&base.to_le_bytes());
        b[47..51].copy_from_slice(&count.to_le_bytes());
        b
    }

    fn entry(chain: u64, index: u64, batch: Vec<u8>) -> Row {
        Row { chain, group: G, body: RowBody::Entry { index, term: 1, batch } }
    }

    #[test]
    fn a_cut_keeps_the_last_offset_through_the_entry_before_it() {
        let mut o = Offsets::default();
        o.see(&entry(1, 1, batch(1, 3)));
        o.see(&entry(2, 2, Vec::new()));
        o.see(&entry(3, 3, batch(4, 2)));
        assert_eq!(o.cut(&G, 4), (5, 3));
        assert_eq!(o.cut(&G, 3), (3, 2), "an empty entry adds no record");
        assert_eq!(o.cut(&G, 2), (3, 1));
        assert_eq!(o.cut(&G, 1), (0, 0));
        o.see(&Row { chain: 4, group: G, body: RowBody::Hard { term: 1, vote: 0, commit: 2 } });
        assert_eq!(o.cut(&G, 3), (3, 2), "the entry at the commit is kept");
        o.see(&Row { chain: 5, group: G, body: RowBody::Cut { from: 3 } });
        o.see(&entry(6, 3, batch(4, 1)));
        assert_eq!(o.cut(&G, 4), (4, 3));
    }
}
