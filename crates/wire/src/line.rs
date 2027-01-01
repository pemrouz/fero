//! The numbers of the line, the calls between the main thread's JavaScript
//! and the kernel (SHAPES 10): each call, each kind of item a take hands up
//! and each kind of health row, said here once. Each constant's doc starts
//! with the page's own words for it; `tests/line.rs` holds the two
//! together.

/// The calls (SHAPES 10.1).
pub mod call {
    /// `hand in`: asks of the main thread's own, and its root calls' ends.
    pub const HAND_IN: u8 = 1;
    /// `take`: the items since the last.
    pub const TAKE: u8 = 2;
    /// `open or close a subscription`, for a reader in this process.
    pub const SUB: u8 = 3;
    /// `read health`.
    pub const HEALTH: u8 = 4;
    /// `drain the recorder`.
    pub const DRAIN: u8 = 5;
    /// `read rows`.
    pub const READ: u8 = 6;
    /// `listen` to a resource's rows, or no longer.
    pub const LISTEN: u8 = 7;
    /// `open or close a resource`.
    pub const OPEN: u8 = 8;
    /// `a fresh point`.
    pub const FRESH: u8 = 9;
    /// `ask a step's questions`.
    pub const STEP: u8 = 10;

    /// Whether a tape says what call `c` gave, when it gave anything
    /// (SHAPES 10.4, kind 30).
    #[must_use]
    pub const fn said(c: u8) -> bool {
        matches!(c, TAKE | READ | OPEN | STEP)
    }
}

/// The verb of a root call's end in call 1, where an own ask has `ASK`'s:
/// no message of a link has verb 0 (server/DESIGN.md 2.9, "In Node", item
/// 5).
pub const ROOT_END_VERB: u8 = 0;

/// The verb of the notes' entry in call 1 (SHAPES 10.2): what the main
/// thread gave its runs by itself, for the tape alone. No message of a link
/// has it.
pub const NOTES_VERB: u8 = 255;

/// The verb of a check's word in call 1 (SHAPES 10.2). No message of a link
/// has it.
pub const WORD_VERB: u8 = 254;

/// The kinds of item a take hands up (SHAPES 10.3).
pub mod item {
    /// `committed batches` for a reader in this process.
    pub const BATCHES: u8 = 1;
    /// `an ask to run`: a call taken.
    pub const CALL: u8 = 2;
    /// `leadership` of a group gained or lost.
    pub const LEADERSHIP: u8 = 3;
    /// `notices`, one a record applied.
    pub const NOTICES: u8 = 7;
    /// `read again`: each row a window changed.
    pub const AGAIN: u8 = 8;
    /// `answers` to an own ask.
    pub const ANSWERS: u8 = 9;
    /// `opened`: a resource's open is done.
    pub const OPENED: u8 = 10;
    /// `a subscription ended`, one of a reader in this process.
    pub const ENDED: u8 = 11;
    /// `a fresh point ended`.
    pub const FRESH: u8 = 12;
    /// `more`: the last item of a take that left items behind.
    pub const MORE: u8 = 13;
    /// `an id named`: the front's, for the hub alone (spec/HEAL.md 2.3).
    pub const NAMED: u8 = 14;
    /// `an open waits for a holder` (spec/HEAL.md 2.3, "Wired").
    pub const WAITS: u8 = 15;
    /// `writes to check` (spec/RULES.md 3).
    pub const CHECK: u8 = 16;
    /// `a table dropped`, for the main thread to close (spec/DROP.md 2).
    pub const DROPPED: u8 = 17;
}

/// The kinds of health row (SHAPES 10.5).
pub mod health {
    /// `a group`.
    pub const GROUP: u8 = 1;
    /// `a link`.
    pub const LINK: u8 = 2;
    /// `the journal`.
    pub const JOURNAL: u8 = 3;
    /// `a machine`, slice 2's draft (spec/HEAL.md 2.1).
    pub const MACHINE: u8 = 5;
    /// `another server of this folder` (spec/DISK.md 2.14).
    pub const BESIDE: u8 = 6;
}
