//! The counters the simulator's coverage minima read (DESIGN 1.3, 2.2).
//!
//! Built only with the `tally` feature. Off, the module, the group's
//! counters and [`crate::Effects`]'s judgements compile to nothing, so a
//! build that ships pays for none of them (CP6). Each counter rises at the
//! site that does what it names, from the step that builds that site.

/// What one group counted. The names are the leader-path page's, as the
/// simulator's path tally has them, less the free list's two: slice 1
/// gives no place to another key (`row-store.7` is slice 3).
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
    /// Removes of nothing.
    pub nothing: u64,
    /// Applies from the judge's tail rows.
    pub from_parts: u64,
    /// Applies from the log's bytes on a leader: earlier terms' entries.
    pub earlier_from_bytes: u64,
    /// Calls taken. Stage D.
    pub calls_taken: u64,
    /// Hand-ins dropped as late. Stage D.
    pub hands_dropped: u64,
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
}
