//! The rows Node hands the journal (spec/SHELL.md 2.6), and what a
//! shell's boot and read-backs give back.

use alloc::vec::Vec;

use wire::num::len64;
use wire::tape::Group;

/// One row Node hands the journal (spec/SHELL.md 2.6): its chain number,
/// its group, and what it holds. Its bytes are the journal's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// Its chain number.
    pub chain: u64,
    /// Its group.
    pub group: Group,
    /// What it holds.
    pub body: RowBody,
}

/// What a journal row holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RowBody {
    /// An entry: its index, its term and its batch, empty for Raft's own
    /// entry at a new term.
    Entry {
        /// Its index.
        index: u64,
        /// Its term.
        term: u64,
        /// Its batch.
        batch: Vec<u8>,
    },
    /// The log from `from` on is cut: the entries after it replace a tail.
    Cut {
        /// The first index cut.
        from: u64,
    },
    /// A config entry (kind 1, type 2 or 3; spec/HEAL.md 2.4): its index,
    /// its term and the change it makes.
    Member {
        /// Its index.
        index: u64,
        /// Its term.
        term: u64,
        /// The change.
        change: wire::rows::Conf,
    },
    /// The hard state.
    Hard {
        /// The term.
        term: u64,
        /// The vote, by Raft id; 0 for none.
        vote: u64,
        /// The commit index.
        commit: u64,
    },
}

impl Row {
    /// The entry it holds: its index, its term and its batch, which a config
    /// entry has none of.
    #[must_use]
    pub fn entry(&self) -> Option<(u64, u64, &[u8])> {
        match &self.body {
            RowBody::Entry { index, term, batch } => Some((*index, *term, batch)),
            RowBody::Member { index, term, .. } => Some((*index, *term, &[])),
            RowBody::Cut { .. } | RowBody::Hard { .. } => None,
        }
    }

    /// Its bytes in the journal: SHAPES 6.3's head, then its body (an
    /// entry's head and batch, a cut's 16 bytes, a hard state's 24). What
    /// `io` writes, and what Node spends of a thread's free space
    /// (spec/HEAL.md 2.11).
    #[must_use]
    pub fn bytes(&self) -> u64 {
        u64::from(wire::journal::ROW_HEAD)
            + match &self.body {
                RowBody::Entry { batch, .. } => u64::from(wire::journal::ENTRY_HEAD) + len64(batch),
                RowBody::Cut { .. } => 16,
                RowBody::Member { change, .. } => u64::from(change.row_len()),
                RowBody::Hard { .. } => 24,
            }
    }

    /// A journal row ([`wire::Reader::log_row`]'s) as Node's row: what a
    /// shell's boot and read-backs give Node. None for a row of another
    /// kind. A batch is not checked past its kind's fields.
    #[must_use]
    pub fn of(row: &wire::journal::Row<'_>) -> Option<Row> {
        use wire::rows::Body;
        let body = match row.any_body()? {
            Body::Entry(e) => {
                RowBody::Entry { index: e.index, term: e.term, batch: e.batch.map(<[u8]>::to_vec).unwrap_or_default() }
            }
            Body::Member { index, term, change } => RowBody::Member { index, term, change },
            Body::HardState { term, vote, commit } => RowBody::Hard { term, vote, commit },
            Body::Cut { index, .. } => RowBody::Cut { from: index + 1 },
            _ => return None,
        };
        Some(Row { chain: row.chain, group: row.group, body })
    }
}

/// R12's list (SHAPES 10.4, kind 1; spec/SHELL.md 3.3): for each type 1
/// entry of the `APPEND`s of the frame `bytes`, in the frame's order, the
/// next of `rows` that is that entry's row, of its group, index, term and
/// batch, written into `list` as a read-back's chain numbers
/// ([`wire::tape::put_chains`]'s form). How many, or 0 when an entry has
/// no such row, or the frame holds no batch. `bytes` is a frame the step
/// took, or the part of one (kind 25), so its header is not read again.
pub(crate) fn rows_of_frame(bytes: &[u8], rows: &[Row], list: &mut Vec<u8>) -> u64 {
    let mut rest = rows.iter();
    let (mut count, mut last) = (0u64, 0u64);
    for m in wire::frame::messages(bytes).filter(|m| m.verb == wire::frame::APPEND) {
        let Ok(wire::raft::Raft::Append(a)) = wire::raft::read(m.verb, m.flags, m.body, wire::raft::MOST) else {
            return 0;
        };
        let group = a.fields.head.group;
        for e in a.entries() {
            let Some(batch) = e.data.batch() else { continue };
            let row = rest.find(|r| {
                r.group == group
                    && matches!(&r.body, RowBody::Entry { index, term, batch: b }
                        if *index == e.index && *term == e.term && b.as_slice() == batch)
            });
            let Some(row) = row else { return 0 };
            if count == 0 {
                wire::num::put_u64(list, row.chain);
            } else {
                wire::num::put_varint(list, row.chain - last);
            }
            (count, last) = (count + 1, row.chain);
        }
    }
    count
}
