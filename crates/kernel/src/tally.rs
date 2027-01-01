//! The counters the counted pins and the simulator's runs read (DESIGN
//! 1.3, 5.3, 5.5).
//!
//! Built only with the `tally` feature. Off, the module, the group's
//! counters and [`crate::Effects`]'s judgements compile to nothing, so a
//! build that ships pays for none of them (CP6). Each counter rises at the
//! site that does what it names, from the step that builds that site.

/// What one group counted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// Repeats: asks at or below their stream's mark.
    pub repeats: u64,
    /// Repeats whose first answer waited on an entry not yet committed.
    pub repeats_tail: u64,
    /// Asks refused `gap`.
    pub gaps: u64,
    /// Judgements where the key's log-end version differed from its
    /// applied one.
    pub end_differs: u64,
    /// Judgements of keys found only in the overlay.
    pub overlay_only: u64,
    /// Field writes to a row not there, refused `absent-row`.
    pub absent: u64,
    /// Guards on a key never written.
    pub never_written: u64,
    /// Guards that failed.
    pub conflicts: u64,
    /// Questions of a step that were a clash (`method-steps.4`).
    pub steps_clashed: u64,
    /// Removes of nothing.
    pub nothing: u64,
    /// Calls that the first line of their table's drop ended before a take
    /// handed them up.
    pub unheard: u64,
    /// Applies from the judge's tail rows.
    pub from_parts: u64,
    /// Applies from the log's bytes on a leader: earlier terms' entries.
    pub earlier_from_bytes: u64,
    /// Runs of field sets the apply folded in one pass (spec/SURFACE.md
    /// 5.14), from tail rows and from bytes.
    pub apply_runs: u64,
    /// Notices let go at takes: rows made and removed in one window
    /// (spec/SURFACE.md 5.15).
    pub let_go: u64,
    /// Calls taken. Stage D.
    pub calls_taken: u64,
    /// Finds of the key index, counted inside the find, whoever made it:
    /// the judge's warming one for each ask, and each find again; the
    /// apply one for each record with a row (CP3).
    pub index_finds: u64,
    /// Slots of the key index those finds read, counted inside the walk:
    /// a find's from the start, the warming's and each going on's. So a
    /// probe walked again from its start shows here, where it would not in
    /// the count of finds (CP3).
    pub index_slots: u64,
    /// Finds of the stream table, counted inside the find: the judge one
    /// for each ask, the apply one for each record with a row (CP3).
    pub stream_finds: u64,
    /// Slots of the stream table those finds read, counted inside the
    /// walk, as `index_slots` (CP3): so ids that share a probe's start show
    /// here as long walks (DESIGN 2.2, "The stream table's start, keyed").
    pub stream_slots: u64,
    /// Records the judge wrote into the open batch, counted there.
    pub records: u64,
    /// Bytes the judge wrote into the open batch, counted at each record's
    /// write (CP2).
    pub batch_bytes: u64,
    /// Bytes of changes the judge copied from asks, counted at the one
    /// call that copies a change, into the open batch (CP2). A copy made
    /// anywhere else is not counted: the kernel's tests read that the take
    /// makes none (`tests/rules.rs`).
    pub change_bytes: u64,
    /// Keys hashed, counted inside the key index's hash, the one the
    /// kernel hashes a key with, whoever calls it (CP4): the judge's
    /// warming one an ask, the apply from bytes one a record with a row,
    /// and the apply from tail rows none. A test reads it before and after
    /// an apply.
    pub hashes: u64,
    /// Records read from an entry's bytes, counted inside the apply's one
    /// read of a batch, whoever calls it (CP4): the apply from bytes reads
    /// each record of its entry, and the apply from tail rows none. A hash
    /// or a read made around those two, with `wire`'s own functions, is
    /// not counted; the kernel's tests scan the apply's files for one
    /// (`tests/rules.rs`).
    pub apply_reads: u64,
    /// Tail rows the resets of a loss and a drop walked (PK7). The places
    /// a step read or wrote are not counted here but inside the only two
    /// ways to a place, [`crate::Chunks::reads`] and
    /// [`crate::Chunks::writes`], whoever reaches them: so a test reads
    /// those three, with the streams and slots below, around a loss or a
    /// drop, and a walk of every place shows as more places read or written
    /// than rows walked, wherever it is made.
    pub reset_rows: u64,
    /// Streams the stream table handed out, to read or to write, counted
    /// inside each way out of it, whoever asked (PK7). A loss reaches one a
    /// tail row, to set its log end back, and a drop's fold one more a
    /// record; a walk of every stream shows here, wherever it is made.
    pub streams_reached: u64,
    /// Slots whose sequences were read or written, counted inside the one
    /// table that holds them, whoever asked (PK7). A loss reaches one a tail
    /// row, and a drop's fold two more a record, its sequence read and set;
    /// a walk of every slot shows here, wherever it is made.
    pub slots_reached: u64,
    /// The walk of the log end, for `shape-rule.2` and `shape-rule.3`
    /// (`shape.rs`; its bound's counted test, DESIGN 2.5): tail rows
    /// indexed and batches its cursor passed; rows let go from the index
    /// and rows whose key moved from the overlay to a place; field changes
    /// folded, each a copy of the row but in a run. Between two cuts, each
    /// row once in each, whatever the lag. And the runs of field sets one
    /// step deep folded in one pass, one copy of the row each
    /// (spec/SURFACE.md 5.12).
    pub walk_indexed: u64,
    pub walk_dropped: u64,
    pub walk_folded: u64,
    pub walk_runs: u64,
    /// The tables records and batches touched, and the bytes they wrote
    /// outside the batch (CP9).
    pub touched: Touched,
    /// What the running calls' list cost (CP11).
    pub call_list: CallList,
    /// `equals` compares whose blocks in the group's room for keys held
    /// more than `COMPARED_KEPT` (`end_value.rs`) bytes, given back after
    /// the compare (CP1; spec/SURFACE.md 5.11): a compare under that keeps
    /// its blocks warm, so in steady state there are none.
    pub compares_given_back: u64,
}

/// CP11's counts: what the running calls' list cost, counted inside the
/// list's own code in `calls.rs`, whoever calls it (DESIGN 2.5, "The
/// running calls at once"). A pin read by these counts, with no bar on
/// time.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CallList {
    /// Running calls read by a walk of the whole list: the walk behind an
    /// ask, a question's find and the take's check of its token, and the
    /// commit's and the drop's passes.
    pub walked: u64,
    /// Asks whose partition name was read for the walk, counted where the
    /// walk takes it.
    pub names: u64,
    /// Running calls' names compared with an ask's.
    pub compared: u64,
    /// Names copied when a run leaves, one for each run that stays.
    pub names_moved: u64,
    /// Running calls moved down a place in the list, by a leave and by
    /// the commit's and the drop's passes.
    pub moved: u64,
}

/// CP9's counts: how many times each table of the group was touched, one
/// count at each site that reads or writes it for a record or a batch, and
/// the bytes those sites wrote outside the batch. The sites a record in
/// steady state reaches count the bytes they write; the sites of a new
/// key, a long row and an answer with no record count their touches only.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Touched {
    /// The key index: a find, a put, a swap.
    pub index: u64,
    /// The places: a key's log-end facts set, a change folded, a place
    /// made.
    pub places: u64,
    /// The overlay: a new key put, its facts set, a key leaving it.
    pub overlay: u64,
    /// Long rows' bytes, kept apart: a change that leaves a row long.
    pub big: u64,
    /// The stream table: a find, a number noted with its kept answer, a
    /// kept answer given its entry's index.
    pub streams: u64,
    /// The slot sequences: a record's sequence taken, and applied.
    pub seqs: u64,
    /// The tail rows: one pushed, its answer sent, popped.
    pub tail: u64,
    /// The rests: an answer with no record held.
    pub rests: u64,
    /// The window of notices: one made, with its row's bytes while
    /// something listens.
    pub window: u64,
    /// The saved copies: one saved, before the open window's first edit of
    /// a place, with its value's bytes (`window.rs`). One a row a window:
    /// with a take each batch and each record's row new to its window, one
    /// a record. CP9's first frame, which holds no take, saves none; its
    /// second, with a take each step, reads this count (DESIGN 5.5).
    pub saved: u64,
    /// The batch rows: one pushed at a seal, its index written, walked by
    /// the commit, popped.
    pub batches: u64,
    /// Writer time: stamped at a seal, and applied.
    pub time: u64,
    /// The bytes those touches wrote outside the batch.
    pub bytes: u64,
}

impl Touched {
    /// The two counts added, table by table.
    #[must_use]
    pub fn plus(self, o: Touched) -> Touched {
        Touched {
            index: self.index + o.index,
            places: self.places + o.places,
            overlay: self.overlay + o.overlay,
            big: self.big + o.big,
            streams: self.streams + o.streams,
            seqs: self.seqs + o.seqs,
            tail: self.tail + o.tail,
            rests: self.rests + o.rests,
            window: self.window + o.window,
            saved: self.saved + o.saved,
            batches: self.batches + o.batches,
            time: self.time + o.time,
            bytes: self.bytes + o.bytes,
        }
    }
}

/// The size of a `T` in bytes, as a count of bytes written.
#[must_use]
pub(crate) const fn size<T>() -> u64 {
    let n = size_of::<T>();
    // A size fits a u64 on every build fero makes (wire's num.rs).
    n as u64
}

/// CP1's view: the room each of a group's buffers holds, in bytes. No
/// buffer gives its block back, so a heap call that grows one shows here
/// as more room; a check reads it before and after steady records.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Room {
    /// The open batch's bytes: the buffer the caller gave at the last seal.
    pub open: u64,
    /// The key index's tables.
    pub index: u64,
    /// Long rows' buffers, their list and its free list.
    pub big: u64,
    /// The overlay's keys and rows.
    pub overlay: u64,
    /// The stream table: its index, its streams and their kept answers.
    pub streams: u64,
    /// The tail's rows, batch rows and rests.
    pub tail: u64,
    /// The apply's room: the read's keys, the batch's hashes and the
    /// fold's buffers.
    pub apply: u64,
    /// The judge's warming room.
    pub warm: u64,
    /// The room of what is judged whole (`whole.rs`): a batch's facts,
    /// notes and answer list, and a merge's and a room write's buffers.
    pub whole: u64,
    /// Of that, each of the four buffers a merge or a room write takes out
    /// and puts back (spec/SURFACE.md 5.9): its records' keys, a room
    /// write's given rows' steps, where each sits, and the keys of the rows
    /// it removes. Apart, so a check sees a buffer not put back, which
    /// leaves no room where one was.
    pub made: [u64; 4],
    /// The group's list of chunks.
    pub share: u64,
    /// The window: its notices, their bytes, its saved copies and their
    /// bytes. A take swaps the notices and their bytes with the caller's
    /// effects, so a check sums those too.
    pub window: u64,
    /// The running calls.
    pub calls: u64,
    /// The walk of the log end: its index of the tail, its kept folds and
    /// its buffers (`shape.rs`; DESIGN 2.5).
    pub walk: u64,
    /// The fence table: its index, its fences, their names and the raises
    /// at the log end (`fences.rs`).
    pub fences: u64,
}

impl Room {
    /// Every buffer's room, the window's with the rest: a take empties it.
    #[must_use]
    pub fn steady(&self) -> u64 {
        self.open
            + self.index
            + self.big
            + self.overlay
            + self.streams
            + self.tail
            + self.apply
            + self.warm
            + self.whole
            + self.share
            + self.window
            + self.calls
            + self.walk
            + self.fences
    }
}

/// A buffer whose room in bytes CP1's view reads.
pub(crate) trait Cap {
    /// Its room, in bytes.
    fn room(&self) -> u64;
}

impl<T> Cap for alloc::vec::Vec<T> {
    fn room(&self) -> u64 {
        size::<T>() * u64::try_from(self.capacity()).unwrap_or(u64::MAX)
    }
}

impl<T> Cap for alloc::collections::VecDeque<T> {
    fn room(&self) -> u64 {
        size::<T>() * u64::try_from(self.capacity()).unwrap_or(u64::MAX)
    }
}

/// The room of a buffer, in bytes.
#[must_use]
pub(crate) fn cap(v: &impl Cap) -> u64 {
    v.room()
}

/// With the tally: what Node's steps did in their order,
/// for the world's `after-lapse` monitor (spec/SHELL.md 5.1).
impl crate::Node {
    /// From now on, this life keeps what each step does, in order, for
    /// [`crate::Node::take_done`]. Without it nothing is kept, so a
    /// server's room is as it was.
    pub fn keep_done(&mut self) {
        if let Some(d) = self.drive.as_mut() {
            d.done.get_or_insert_with(alloc::vec::Vec::new);
        }
    }

    /// What the steps did since the last take, in the order Node did it:
    /// each batch sealed, each entry applied and each gain taken. Empty
    /// unless [`crate::Node::keep_done`] was asked.
    pub fn take_done(&mut self) -> alloc::vec::Vec<crate::consensus::Done> {
        self.drive.as_mut().and_then(|d| d.done.as_mut()).map(core::mem::take).unwrap_or_default()
    }
}
