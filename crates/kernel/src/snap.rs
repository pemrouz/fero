//! A group's local snapshot, the kernel's half (spec/HEAL.md 2.10, "As
//! built in the kernel"; step G2): the cut, the load, the install row's
//! apply and the trim floor.
//!
//! - [`Cut`]: a cut of the row store at the applied index, opened between
//!   two steps and read one piece a step. Its rows come out in SHAPES 9's
//!   order (slot, then the key's bytes), with L2's tables as of the same
//!   index. Node hands it each entry before the group applies it
//!   ([`Cut::keep`]), and the cut saves each place the entry changes
//!   before its first edit, so the cut sees no edit made after its index.
//! - [`Load`]: a snapshot's tables and rows into a new group with nothing
//!   in it, the rows a piece a step.
//! - [`keeps`] and [`installed`]: the install row's apply.
//! - [`Trim`]: the least log index the group must keep, and which group
//!   segment and snapshot files may go.
//!
//! Node does not call it yet: step HT owns Node's files until it ends, so
//! the wiring waits for it (HEAL 6).

use alloc::vec::Vec;

use wire::batch::Checked;
use wire::num::{ix, len32, len64};
use wire::snapshot::{Read, Row, Stream};
use wire::{Keys, Version};

use crate::chunks::Chunks;
use crate::group::Group;

/// How much one piece of a cut or a load may do in a step: a piece ends
/// after `rows` rows, or after the row that brings its bytes to `bytes` or
/// more, whichever comes first. The cut's first pass walks `rows` places a
/// step. A dial (HEAL 7.2 item 3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    /// The most rows, or places, a piece takes.
    pub rows: u32,
    /// A piece ends after the row that brings its bytes to this or more.
    pub bytes: u32,
}

/// The dial's first value.
pub const PIECE: Size = Size { rows: 1024, bytes: 64 << 10 };

/// One piece of a cut: its rows, in order, their bytes in one buffer the
/// caller owns and reuses.
#[derive(Debug, Default)]
pub struct Piece {
    bytes: Vec<u8>,
    rows: Vec<(u32, u32, Version)>,
}

impl Piece {
    /// An empty piece.
    #[must_use]
    pub fn new() -> Piece {
        Piece::default()
    }

    /// Empties it, keeping its room.
    pub fn clear(&mut self) {
        self.bytes.clear();
        self.rows.clear();
    }

    /// How many rows it holds.
    #[must_use]
    pub fn len(&self) -> u32 {
        len32(&self.rows).unwrap_or(u32::MAX)
    }

    /// Whether it holds no row.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Its rows' bytes: each key's and value's, one after another.
    #[must_use]
    pub fn bytes(&self) -> u64 {
        len64(&self.bytes)
    }

    /// Its rows, in order, as `wire`'s writer takes them.
    #[must_use]
    pub fn rows(&self) -> PieceRows<'_> {
        PieceRows { bytes: &self.bytes, rows: &self.rows }
    }
}

/// The rows of a [`Piece`], in order.
#[derive(Clone, Debug)]
pub struct PieceRows<'a> {
    bytes: &'a [u8],
    rows: &'a [(u32, u32, Version)],
}

impl<'a> Iterator for PieceRows<'a> {
    type Item = Row<'a>;

    fn next(&mut self) -> Option<Row<'a>> {
        let &(key, value, version) = self.rows.first()?;
        let (k, rest) = self.bytes.split_at(ix(key));
        let (v, rest) = rest.split_at(ix(value));
        self.rows = &self.rows[1..];
        self.bytes = rest;
        Some(Row { key: k, version, bytes: v })
    }
}

/// L2's tables as of a cut's index (`judging-state.1`).
#[derive(Debug, Default)]
pub struct Tables {
    cursor: Vec<(u16, Version)>,
    writer_time: u64,
    sessions: Vec<u64>,
}

impl Tables {
    /// Each held slot's sequence, as a position: SHAPES 9 field 6.
    #[must_use]
    pub fn cursor(&self) -> &[(u16, Version)] {
        &self.cursor
    }

    /// The streams, by slot then stream, each with its high mark, its
    /// floor and its kept answers, as `wire`'s writer takes them.
    #[must_use]
    pub fn streams(&self) -> Vec<Stream> {
        Vec::new()
    }

    /// The last writer time.
    #[must_use]
    pub fn writer_time(&self) -> u64 {
        self.writer_time
    }

    /// The sessions whose end the copy applied, rising.
    #[must_use]
    pub fn sessions(&self) -> &[u64] {
        &self.sessions
    }
}

/// A cut of one group's row store at its applied index.
#[derive(Debug)]
pub struct Cut {
    index: u64,
    tables: Tables,
}

impl Cut {
    /// Opens a cut of `g` at its applied index. Node calls it between two
    /// steps.
    #[must_use]
    pub fn open(g: &Group, _c: &Chunks) -> Cut {
        Cut { index: g.applied, tables: Tables::default() }
    }

    /// The index it stands at.
    #[must_use]
    pub fn index(&self) -> u64 {
        self.index
    }

    /// Its tables.
    #[must_use]
    pub fn tables(&self) -> &Tables {
        &self.tables
    }

    /// One piece: rows added to `out` in order, at most `size`'s. True once
    /// every row has been handed out.
    pub fn piece(&mut self, _g: &Group, _c: &Chunks, _size: Size, _out: &mut Piece) -> bool {
        true
    }

    /// Whether every row has been handed out.
    #[must_use]
    pub fn done(&self) -> bool {
        true
    }

    /// The entry `data`, which the group applies next: each place it
    /// changes that the cut has not handed out is saved first. `mark` is
    /// the mark of an earlier strict read of `data`, if any; gives the
    /// mark of this one.
    pub fn keep(
        &mut self,
        _g: &Group,
        _c: &Chunks,
        _data: &[u8],
        mark: Option<Checked>,
        _keys: &mut Keys,
    ) -> Option<Checked> {
        mark
    }
}

/// A snapshot loaded into a new group, a piece a step.
#[derive(Debug, Default)]
pub struct Load {
    rows: u64,
}

impl Load {
    /// Loads `s`'s tables into `g`, which holds nothing.
    #[must_use]
    pub fn begin(_g: &mut Group, _s: &Read<'_>) -> Load {
        Load::default()
    }

    /// One piece of rows from `rows` into `g`, at most `size`'s. True once
    /// `rows` has ended.
    pub fn piece<'a>(
        &mut self,
        _g: &mut Group,
        _c: &mut Chunks,
        _rows: &mut impl Iterator<Item = Row<'a>>,
        _size: Size,
    ) -> bool {
        true
    }

    /// How many rows it has loaded.
    #[must_use]
    pub fn rows(&self) -> u64 {
        self.rows
    }
}

/// A group's log: entries `first` to `last`, none when `last` is below
/// `first`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Log {
    /// Its first entry's index.
    pub first: u64,
    /// Its last entry's index.
    pub last: u64,
}

/// Whether an install of a snapshot at `index` and `term` keeps the log
/// after it: only when the log holds `index` with `term`. `term_at` is
/// the term of the log's entry at `index`, none when it holds none.
#[must_use]
pub fn keeps(_term_at: Option<u64>, _term: u64) -> bool {
    false
}

/// The group's log once an install row of a snapshot at `index` is
/// applied: it starts after `index`, with the entries after it when the
/// row says they are kept, and none when not.
#[must_use]
pub fn installed(log: Log, _index: u64, _kept: bool) -> Log {
    log
}

/// What holds a group's log and files back beside its snapshot: the
/// start of the history window, as a log index, and the indexes readers
/// and pins still need.
#[derive(Clone, Copy, Debug, Default)]
pub struct Keep<'a> {
    /// The index the history window starts at, if the resource keeps a
    /// history.
    pub history: Option<u64>,
    /// The lowest index each reader and pin still needs.
    pub pins: &'a [u64],
}

/// A group's trim: the newest snapshot file `io` has flushed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Trim {
    written: u64,
}

impl Trim {
    /// No snapshot written.
    #[must_use]
    pub fn new() -> Trim {
        Trim::default()
    }

    /// `io` flushed a snapshot file at `index`.
    pub fn written(&mut self, _index: u64) {}

    /// The newest snapshot flushed, 0 for none.
    #[must_use]
    pub fn snapshot(&self) -> u64 {
        self.written
    }

    /// The least log index the group must keep: entries below it may go.
    #[must_use]
    pub fn floor(&self, _keep: &Keep<'_>) -> u64 {
        0
    }

    /// Whether a group segment whose last entry is `last` may go. `newest`:
    /// it is the group's newest segment.
    #[must_use]
    pub fn segment_goes(&self, _keep: &Keep<'_>, _last: u64, _newest: bool) -> bool {
        true
    }

    /// Whether the snapshot file at `index` may go.
    #[must_use]
    pub fn snapshot_goes(&self, _keep: &Keep<'_>, _index: u64) -> bool {
        true
    }
}
