//! Refusal codes (SHAPES 11.7): the number of each code fero's own code
//! writes or acts on, said here once. The page has the names and what each
//! means to an app; `tests/code.rs` holds these to its table.

/// Not a refusal: done.
pub const DONE: u8 = 0;

// ---- 1 to 49: fix the call ----

/// `unencodable`: a room write's row that is `undefined`.
pub const UNENCODABLE: u8 = 2;
/// `bad-key`: a path that names `__proto__` (`shape-rule.2`).
pub const BAD_KEY: u8 = 3;
/// `bad-shape`: bytes that do not decode; a field write below a value that
/// holds no such field (`shape-rule.2`, `.3`).
pub const BAD_SHAPE: u8 = 5;
/// `bad-arg`: `touch()` with no ttl on a row with no end at the log end
/// (spec/SURFACE.md 5.13 pick 7).
pub const BAD_ARG: u8 = 7;
/// `field-ttl`: a ttl on a field write, or on an op or a merge on a field
/// (`field-records.2`).
pub const FIELD_TTL: u8 = 8;
/// `too-large`: a write no batch takes (`links.4`).
pub const TOO_LARGE: u8 = 11;
/// `bad-name`: a name that is not the caller's to use.
pub const BAD_NAME: u8 = 6;
/// `bad-path`: a key whose row has more or fewer steps than its resource's
/// rows (`resource-shape.1`).
pub const BAD_PATH: u8 = 4;
/// `room-too-large`: a room write whose records could never fit one empty
/// batch (`room-write.2`).
pub const ROOM_TOO_LARGE: u8 = 12;
/// `cross-partition`: a batch whose writes are in two partitions or more.
pub const CROSS_PARTITION: u8 = 13;
/// `no-rows`: a write a resource that keeps no rows cannot take: anything
/// but a whole-row set with no guard, op, ttl or tie (`stream-rows.1`).
pub const NO_ROWS: u8 = 14;
/// `absent-row`: a field write to a row that is not there.
pub const ABSENT_ROW: u8 = 15;
/// `absent-path`: a field write whose parent field is not there.
pub const ABSENT_PATH: u8 = 16;
/// `sparse-hole`: a remove of an array's own item or its `length`
/// (`shape-rule.2`).
pub const SPARSE_HOLE: u8 = 17;
/// `schema`: a value the resource's schema refuses.
pub const SCHEMA: u8 = 18;
/// `invalid`: a value the resource's validation refuses.
pub const INVALID: u8 = 19;
/// `methods-only`: a plain write where the server has methods.
pub const METHODS_ONLY: u8 = 20;
/// `no-such-method`: a call of a method the server does not have.
pub const NO_SUCH_METHOD: u8 = 22;
/// `forbidden`: an ask from outside on a slot leader's own stream.
pub const FORBIDDEN: u8 = 21;

// ---- 50 to 69: an expected answer ----

/// `conflict`: a guard that does not hold.
pub const CONFLICT: u8 = 50;
/// `fenced`: a write under a lock another holds now.
pub const FENCED: u8 = 51;
/// `rule`: a write a rule of the app refuses.
pub const RULE: u8 = 52;
/// `rule-threw`: the app's check of a write threw.
pub const RULE_THREW: u8 = 53;
/// `rule-timeout`: a method called on a row waits for something outside it.
pub const RULE_TIMEOUT: u8 = 54;
/// `threw`: app code threw.
pub const THREW: u8 = 56;
/// `lapsed`: the attempt's session lapsed before its group took it. A
/// group's first such refusal of a session is that session's end in its log
/// (SHAPES 5.2).
pub const LAPSED: u8 = 60;

// ---- 70 to 89: not now ----

/// `read-only`: the write gate is read-only.
pub const READ_ONLY: u8 = 70;
/// `disk-full`: given at once, with no record.
pub const DISK_FULL: u8 = 71;
/// `backpressure`: a reader or a writer too far behind.
pub const BACKPRESSURE: u8 = 72;

// ---- 90 to 99: it may have committed ----

/// `unknown`: a deposed leader cannot know whether the record will commit.
pub const UNKNOWN: u8 = 91;

// ---- 100 to 119: a read threw, or a link ended ----

/// `ended`: a newer link to the same peer replaced this one. A subscription
/// that ends as asked says [`END`].
pub const ENDED: u8 = 102;
/// `expired`: the place asked for is no longer kept.
pub const EXPIRED: u8 = 104;
/// `bad-cursor`.
pub const BAD_CURSOR: u8 = 105;
/// `redeployed`.
pub const REDEPLOYED: u8 = 106;
/// `view-too-big`.
pub const VIEW_TOO_BIG: u8 = 107;

// ---- 120 to 139: at open, to an admin, or in health ----

/// `config`: the start's settings do not hold together.
pub const CONFIG: u8 = 120;
/// `dir-held`: another process holds the dir.
pub const DIR_HELD: u8 = 122;
/// `wrong-project`: a peer of another project.
pub const WRONG_PROJECT: u8 = 123;
/// `wrong-cluster`: a failed resource check.
pub const WRONG_CLUSTER: u8 = 124;
/// `no-server-here`: a server cannot run on this platform.
pub const NO_SERVER_HERE: u8 = 126;
/// `dir-condemned` (`journal.12`).
pub const DIR_CONDEMNED: u8 = 129;
/// `group-tainted` (`journal.16`).
pub const GROUP_TAINTED: u8 = 130;
/// `dir-version` (`journal.17`).
pub const DIR_VERSION: u8 = 131;
/// `journal-unreadable`.
pub const JOURNAL_UNREADABLE: u8 = 132;

// ---- 140 to 159: inside fero only ----

/// `no-leader`: a write dropped while no leader is known.
pub const NO_LEADER: u8 = 140;
/// `moved`: the leader is elsewhere, at the address given.
pub const MOVED: u8 = 141;
/// `retry`: this copy cannot judge the write now.
pub const RETRY: u8 = 142;
/// `end`: a subscription ended as asked.
pub const END: u8 = 143;
/// `gap`: a stream's numbers skipped one.
pub const GAP: u8 = 144;
/// `dropped`: the resource is being removed, or is gone (spec/DROP.md).
pub const DROPPED: u8 = 147;

/// Whether a code is 0, done, or one of the 78 SHAPES 11.7 names.
#[must_use]
pub const fn is_named(code: u8) -> bool {
    matches!(code, 0..=26 | 50..=60 | 70..=75 | 90..=93 | 100..=109 | 120..=132 | 140..=147)
}
