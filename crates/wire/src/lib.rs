//! The bytes of SHAPES (`spec/SHAPES.md`), and nothing else.
//!
//! This crate writes and reads the byte forms the page fixes: numbers and
//! text (SHAPES 1), a partition's slot (2), a version (3.1, 3.2), a cursor
//! (3.3), a value (4), a change, a record and a batch (5.1 to 5.3) with its
//! checksum, on the wire a frame (7.1, 7.2) and the link messages of
//! slice 1a (7.3, 7.5, 7.6), the parts of an ask the judge reads among
//! them, and a hand-in (10.2). It also holds the edit laws on value bytes:
//! setting or removing a field inside a value.
//!
//! It holds no state, makes no decision and knows no rule: the kernel decides
//! and calls this crate for bytes. (Its own unit test build alone counts the
//! bytes every reader steps over, for E3, `equals`' count: `num.rs`.) So the rule markers live in the kernel,
//! and this crate needs no dependency at all.
//!
//! The forms come in the order of the kernel's design
//! (`crates/kernel/DESIGN.md`, section 6, stage A). Built so far:
//! - `num`: whole numbers, the strict reader and the one bridge to `usize`;
//! - `text`: runs of bytes, and text;
//! - `crc`: the checksum;
//! - `version`: a version, as a position and as a number;
//! - `slot`: a partition's slot, from its hash;
//! - `value`: a value, written, read strictly, walked and compared;
//! - `edit`: a field set or removed inside a value's bytes, by `data` 5's
//!   laws;
//! - `change`: a change, its key as two lists of steps, `at` and the value;
//! - `record`: a record in the log, written in place into a batch's buffer
//!   and read strictly, its marks and its unknown tail included;
//! - `batch`: a batch, sealed in place under one checksum, and read
//!   strictly from one Raft entry's bytes;
//! - `ask`: the parts of an ask the judge reads, and one write's bytes,
//!   its change, its guard and its mark; and the whole `ASK`, written and
//!   read strictly;
//! - `again`: the read that encodes again (`links.5`): an `ASK`'s body
//!   in a form with one meaning that is not the legal one, written in its
//!   legal form for the strict read;
//! - `frame`: a frame on a link and the walk of its messages; a frame
//!   sealed over parts that several frames share;
//! - `cursor`: a cursor, and its run of slots that messages hold;
//! - `link`: `HELLO` and `PING`;
//! - `answer`: `ANSWER`, and the resource check's answer it may carry;
//! - `flow`: `SUB`, `SNAP`, `DELTA` and `END`;
//! - `raft`: the Raft verbs of slice 1 (SHAPES 7.4), `VOTE`, `VOTED`,
//!   `APPEND`, `APPENDED` and `TIMEOUT-NOW`, every term and index held to
//!   the bound the caller gives (`links.7`'s check, since slice 1b's H4a);
//! - `tape`: the recorder's tape (SHAPES 10.4): the file's header, each
//!   event kind, the strict reader that cuts a torn last event, and a
//!   running FNV-1a for the effects digest (`spec/RECORDER.md`).
//! - `file`: the file header every binary file starts with (SHAPES 6.2),
//!   one writer and one reader for the tape and the journal;
//! - `journal`: a journal segment and its rows (SHAPES 6.3 to 6.6), the
//!   stand-in journal's bytes in slice 1a (`spec/RECORDER.md` 2.3);
//! - `boot`: the boot record (SHAPES 6.2, file kind 1), which a dir's new
//!   holder writes before it reads the folder it retired (slice 1b's H2);
//! - `hand`: a hand-in (SHAPES 10.2), what one turn of an ask's app code
//!   hands down: the group, the ask it answers, how the turn ended, and
//!   its changes, each its number in the run and one write as an ask holds
//!   it (the kernel's stage D);
//! - `rows`: slice 2's journal rows (SHAPES 6.3, 6.7): a repair, an
//!   install and a member change, and a reader of a row of any kind;
//! - `raft_heal`: slice 2's Raft verbs (SHAPES 7.4), `SNAPSHOT`, `QUIET`,
//!   `REPAIR`, `REPAIRED`, `TRANSFER` and `LEAVE`, with the group's
//!   incarnation in their head, and the new bits of `APPENDED` and
//!   `TIMEOUT-NOW`;
//! - `link_heal`: slice 2's link verbs (SHAPES 7.3), the soft directory's
//!   `ANNOUNCE`, `WITHDRAW`, `LOOKUP` and `LISTING`, and `HINT`;
//! - `system`: slice 2's system records (SHAPES 8), one record read alone
//!   and each body written, and the `ASK` of kind 6 that carries a group
//!   record to the home group;
//! - `snapshot`: a local snapshot's file (SHAPES 6.8, 9), its head
//!   checked by its own checksum, its rows and L2's five tables in blocks;
//! - `groupseg`: a group segment (SHAPES 6.9), a group's own rows with an
//!   index by entry that their replay must give;
//! - `ids`: the resource id file (SHAPES 6.10) and the store's id object
//!   (SHAPES 6.12);
//! - `marks`: a group copy's bad marks and its unsure mark (SHAPES 6.11).
//!
//! Every read is strict but `again`'s, which takes more forms and writes
//! the legal one. None panics or reads past the end of its bytes: each
//! gives a [`Refused`] that names what was wrong, and a strict read leaves
//! the reader where it was.
//!
//! Rules this crate keeps: no `std`, no `unsafe`, no dependency, no hashed
//! containers, no floats, no build-time setting or file read while building,
//! no `#[path]`, no code picked by the target, and no `usize` or `isize`
//! outside `num.rs`, the one bridge to slice positions. The WASM build is
//! 32-bit and the native build is 64-bit; both must give the same bytes.
//! `tests/rules.rs` reads the source and fails if a rule is broken.

#![no_std]

extern crate alloc;

pub mod again;
pub mod answer;
pub mod ask;
pub mod batch;
pub mod boot;
pub mod change;
pub mod crc;
pub mod cursor;
pub mod edit;
pub mod file;
pub mod flow;
pub mod frame;
pub mod groupseg;
pub mod hand;
pub mod ids;
pub mod journal;
pub mod link;
pub mod link_heal;
pub mod marks;
pub mod num;
pub mod op;
pub mod parts;
pub mod raft;
pub mod raft_heal;
pub mod record;
pub mod rows;
pub mod slot;
pub mod snapshot;
pub mod system;
pub mod tape;
pub mod text;
pub mod value;
pub mod version;

pub use num::Reader;
pub use value::Keys;
pub use version::Version;

/// Why bytes were refused. A read gives one of these in place of a panic,
/// and its name says what was wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The bytes end before the field does.
    PastEnd,
    /// A `varint` written longer than its shortest form. SHAPES 1 makes only
    /// the shortest form legal, so a value has one form and a strict decode
    /// shows bytes canonical.
    LongVarint,
    /// A `varint` of 2^64 or more: its tenth byte holds more than the top
    /// bit of a `u64`, or says more bytes follow.
    BigVarint,
    /// A `text` whose bytes are not UTF-8.
    NotUtf8,
    /// A version's epoch past what its number holds: the split of SHAPES
    /// 3.2 gives the epoch the bits the sequence leaves.
    EpochTooBig,
    /// A version's sequence past what its number holds.
    SeqTooBig,
    /// A version's number of 2^63 or more (SHAPES 3.2: below 2^63).
    NumberTooBig,
    /// Value tag 0, which is never a value (SHAPES 11.2). A tag past the
    /// base set, 11 and up, whose body's length fits, is
    /// [`Refused::MustUnderstand`].
    BadTag,
    /// A float, value tag 6, that holds a whole number of `i32` other than
    /// -0: tag 5 is its one legal form (SHAPES 4), so the float is not.
    IntAsFloat,
    /// A float, value tag 6, that is a NaN in other bits than its one form,
    /// `0x7FF8000000000000` (SHAPES 4). `Object.is` reads any two NaNs as
    /// the same, so a NaN has one form, and two values a client reads as
    /// the same have the same bytes.
    OtherNan,
    /// An int, value tag 5, past `i32`: JavaScript's encoder writes such a
    /// number as a float, so the int is not its legal form.
    IntTooBig,
    /// An object that names one key twice. A JavaScript object keeps one
    /// of them, so the bytes would have two forms.
    DuplicateKey,
    /// A value with more than 60 objects and arrays one inside another
    /// (SHAPES 1: a value nests at most 60 deep).
    TooDeep,
    /// Bytes after a value that should end its bytes.
    Trailing,
    /// A remove of an array's item, or of its `length`: it would leave a
    /// hole, which a value cannot hold. `data` 5 throws here too; the
    /// writer sends the array without the item instead.
    SparseHole,
    /// A remove that names no field: a whole row's remove is not an edit.
    EmptyPath,
    /// A field path that steps by a name JavaScript reads from a prototype,
    /// not from the value: one of the twelve names every value inherits
    /// from `Object.prototype` (`toString`, `constructor`, `__proto__`, ...)
    /// at any step of a write or a remove, or, in a write, a name below
    /// bytes that is not an index or `length` (`byteLength`, `buffer`,
    /// `map`, ...). `data` 5 reads a function or a number there, which no
    /// value's bytes hold and which differs between engines, so an edit
    /// could not give `data` 5's row.
    Inherited,
    /// A key's step whose tag is not 1, a text, or 2, a number (SHAPES 5.1).
    BadStep,
    /// A number step of 2^53 or more, in a key or in `at` (SHAPES 5.1). A
    /// JavaScript client reads a number step as a JavaScript number, exact
    /// only below 2^53, so a larger one could name another field, row or
    /// slot there than here.
    StepTooBig,
    /// A key whose row key has no step: every change names a row, its
    /// partition first (`record-key.1`).
    EmptyKey,
    /// A code a reader must understand and this one does not know yet:
    /// change type 3, record kind 4 (a system record, which only its own
    /// reader takes, [`crate::Reader::system_record`]) or 7 (SHAPES 11.3,
    /// 11.11), or a value tag past the base set, 11 and up, whose body's
    /// length fits (11.2; tags 11 to 13 are kept by name with no layout
    /// yet).
    MustUnderstand,
    /// A kind byte whose bits do not fit together (SHAPES 5.2): an outcome
    /// or a bare mark with a change type or `at`, a bare mark with bit 6
    /// clear, or an expiry whose kind byte is not a remove's alone. In an
    /// ask's item (SHAPES 7.5 field 14), a record kind other than a data
    /// change or a bare mark, or a more-flags byte other than a ttl's, an
    /// op's, both, or a room write's alone; a bare mark's kind byte is
    /// `0x48` and nothing else.
    /// An ask's write alone ([`crate::Reader::ask_write`]) also refuses a
    /// bare mark, and so does a hand-in's change, which is read as one
    /// (SHAPES 10.2). In a record and an ask alike, change type 3 is refused
    /// first, as [`Refused::MustUnderstand`] (SHAPES 11.11 rule 3).
    BadKind,
    /// A kind byte's bit 6 that does not match its stream (SHAPES 5.2 field
    /// 2): bit 6 says the stream and number are a deriver reader's stream
    /// and mark, so it is set exactly when the stream's bit 63 is. A mark
    /// with no such stream, or such a stream with no mark, would be judged
    /// and applied as the other. In a hand-in (SHAPES 10.2), a change with
    /// bit 6 set: a handler's write goes in the slot leader's stream
    /// (`stream-numbers.12`), which is no deriver reader's.
    BadMark,
    /// A record's last more-flags byte of 0: a writer with no flag to set
    /// leaves the kind byte's bit 7 clear (SHAPES 5.2).
    EmptyFlags,
    /// A bare mark's output slot of 4,096 or more (SHAPES 2, 5.2 field
    /// 11, 7.5 field 14).
    BadSlot,
    /// An outcome other than 1 to 4, a refusal code of 0, which means done,
    /// an outcome's key with a field-path step, or an outcome 4 whose key
    /// has more steps than its room's one; or an expiry's key with a
    /// field-path step, or a reason other than 1 to 4 (SHAPES 5.2 field 11).
    BadOutcome,
    /// A batch whose length is not its entry's, or is shorter than an empty
    /// batch; or, when sealing, a buffer with no batch begun in it, or a
    /// batch past a `u32`'s count of bytes (SHAPES 5.3).
    BadLength,
    /// A batch whose checksum is not the CRC of its other bytes (SHAPES 5.3
    /// field 10, `batch-checksum.1`).
    BadCrc,
    /// A batch whose entry kind is not 0, records. Kind 1, a member change,
    /// has bytes that are open (SHAPES question 11), so it is not read yet.
    BadEntryKind,
    /// An ask's guard kind of 7 or more (SHAPES 7.5 field 15): a frame that
    /// does not decode (`links.3`), never a write taken unguarded.
    BadGuard,
    /// A frame whose first byte is not `0xF5` (SHAPES 7.1 field 1).
    BadMagic,
    /// A field the shape says is zero that is not: a frame's reserved
    /// field (7.1 field 3), a client's member id (7.3 `HELLO` field 5), a
    /// hint's fields 3, 6, 7, 10 and 19, a write's or a hint's path, a root
    /// call's fields 6, 7 and 10, an ask's or an answer's stage of 1 or 2,
    /// not built yet (7.5, 11.6), a resource check answer's method count,
    /// and a layout run's slot version (7.5 field 12), until the slices
    /// that give them their bytes. A hint's field 13, its count, is
    /// [`Refused::BadCount`].
    NotZero,
    /// A frame whose body is past the cap its reader's caller gives (SHAPES
    /// 7.1 field 4): it ends the link. Slice 2's: a `SNAPSHOT` chunk past
    /// 64 KiB (7.4).
    TooBig,
    /// A message whose verb SHAPES 11.1 does not list: it ends the link
    /// (7.2).
    BadVerb,
    /// A message whose verb SHAPES 11.1 lists but this crate does not read
    /// yet: `DOOR` and `DIAG` (slice 7), the Raft family, whose links come
    /// in slice 1b, and `CREDIT` (slice 4).
    VerbNotYet,
    /// A message with a flag bit its verb does not name (SHAPES 7.2 field
    /// 2, `links.3`), or flags that do not fit together: an `ANSWER`'s
    /// skipped, result or version bit with a refusal code, skipped with a
    /// version, a result with a version, or a check's answer with
    /// `wrong-cluster` (7.5); a hint without its resource check.
    BadFlags,
    /// A code its field does not name: a `HELLO`'s role, an ask's kind (3,
    /// an `alter`, and 4, a recover, have no fields drawn yet), a stage, an
    /// `ANSWER`'s code (0 or one 11.7 names), a selector kind other than 1
    /// to 3, a mode, a partition's link or a one-time read in log mode, a
    /// picture's format, an `END`'s code, a cursor's format (SHAPES 3.3, 7,
    /// 11), or a group's leader hint past its members.
    BadCode,
    /// A cursor's slots not in their one legal form (SHAPES 3.3): a count
    /// past 4,096, slots that do not strictly rise, a count of 0 where the
    /// shape gives at least one slot, or more than one slot in a
    /// partition's `SUB` (7.6 field 6).
    BadCursor,
    /// An ask whose count of writes does not fit its kind (SHAPES 7.5 field
    /// 13): 1 for a write, 0 for a call and a hint, in slice 1; a write's or
    /// a call's call id of 0 (field 19, a count of attempts from 1); a
    /// `SUB`'s partition key of more than one step (7.6 field 7); a
    /// picture's part of no row that is not its last; or a `DELTA` of no
    /// run, or with a run of no record.
    BadCount,
    /// A resource check answer's layout not in its one legal form (SHAPES
    /// 7.5 field 12), the whole map: a run of no slot, a gap, an overlap, a
    /// run past slot 4,095, a map that ends short, two touching runs of one
    /// group, groups whose numbers do not strictly rise, a group whose
    /// members do not strictly rise by peer id, or a run whose group is not
    /// listed.
    BadLayout,
    /// A hand-in whose own fields do not fit (SHAPES 10.2): an outcome
    /// other than 0 to 2; a refusal code of 0, which means done, so no
    /// refusal has it; a change's number in the run of 0, or one not above
    /// the number before it in the same hand-in; or group "none", a root
    /// call's, with outcome 0 or with a change. It names a fault in the
    /// bytes, inside one process: it is no refusal code of SHAPES 11.7.
    BadHand,
    /// A Raft term or log index past the bound its reader is given: a
    /// peer's frame is given 2^62 - 1 (SHAPES 7.4, `links.7`), so a
    /// message's term, a log term, an index, a commit, a hint, an entry's
    /// term or its index at or above 2^62 does not decode; or an entry's
    /// index past 2^64, whatever the bound. Like every name here it is no
    /// refusal code of SHAPES 11.7.
    RaftTooBig,
    /// An op's bytes (SHAPES 7.5 field 16, since slice 4's step A2) not in
    /// their one form: a kind other than 1 to 6, a bounds byte of 0 or
    /// with a bit other than 0 and 1, or an op on a change that is not an
    /// update with no `at`; or a touch (kind 6) on a field path, with a
    /// value other than `undefined`, or in a hand-in.
    BadOp,
    /// A room write (SHAPES 7.5 field 14 with more-flags bit 6, since
    /// slice 4's merges' and rooms' step; spec/SURFACE.md 5.9) not in its
    /// one form: a row key of more steps than one (one of none is
    /// [`Refused::EmptyKey`], as any write's is), a field path,
    /// `at` or an insert, an update whose value is not an object, a guard
    /// other than none, or a room write in a batch; or a hand-in's change
    /// that is a room write, since a handler's room write is an own ask.
    BadRoom,
    /// A write's ttl (SHAPES 7.5 field 20, since slice 4's A3;
    /// spec/SURFACE.md 5.13 pick 8) not in its one form: 0, or 2^53 and
    /// more, or a ttl on a remove, an insert or a change with `at`.
    BadTtl,
    /// Slice 2's: a list the shape says rises strictly that does not, or
    /// a peer named in two lists that share no peer: a snapshot's voters
    /// or learners, or a peer among both (SHAPES 7.4 `SNAPSHOT`, 9 field
    /// 5); a `HINT`'s groups (7.3); a group record's voters, learners or
    /// placement, the members record's members, a recover's kept copies or
    /// a placement record's peers (8).
    BadList,
    /// Slice 2's: a group record whose fields do not fit its kind (SHAPES
    /// 8, "The group record's kinds"): a founding with no voter, an empty
    /// placement or an `at` that is not 0; a first placement with anything
    /// but its placement, or an empty one; an update with no voter, no
    /// leader hint, an empty placement, a preferred member or an `at` of 0;
    /// a lead hint with anything but a preferred member, or none.
    BadGroup,
}
