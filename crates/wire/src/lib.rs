//! The bytes of SHAPES (`spec/SHAPES.md`), and nothing else.
//!
//! This crate writes and reads the byte forms the page fixes, and holds the
//! edit laws on value bytes: a field set or removed inside a value.
//! `README.md` says which file holds which form.
//!
//! It holds no state, makes no decision and knows no rule: the kernel decides and calls this crate
//! for bytes. So the rule markers live in the kernel, and this crate needs no dependency at all.
//! (Its own unit test build alone counts the bytes every reader steps over, for `equals`:
//! `num.rs`.)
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
pub mod change;
pub mod code;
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
pub mod line;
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
pub mod start;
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
    /// partition first (`record-key.1`); or a log read's lens with a field
    /// path and no row key (SHAPES 7.6).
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
    /// field (7.1 field 3), a client's or a directory's own member id or
    /// disk id (7.3 `HELLO` fields 5 and 7), a
    /// hint's fields 3, 6, 7, 10 and 19, a write's or a hint's path, a root
    /// call's fields 6, 7 and 10, an ask's or an answer's stage of 1 or 2,
    /// not built yet (7.5, 11.6), a resource check answer's method count,
    /// and a layout run's slot version (7.5 field 12), until the slices
    /// that give them their bytes; and a log reader's `CREDIT` where a
    /// link's is read. A hint's field 13, its count, is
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
    /// yet: `DOOR`, `DIAG` and those of a healing group.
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
    /// to 4, a mode, a partition's link or a one-time read in log mode, a
    /// log read in state mode, its start or end past those drawn or a
    /// version or count back on the root, a picture's format, an `END`'s
    /// code, a cursor's format (SHAPES 3.3, 7, 11), or a group's leader
    /// hint past its members.
    BadCode,
    /// A cursor's slots not in their one legal form (SHAPES 3.3): a count
    /// past 4,096, slots that do not strictly rise, a count of 0 where the
    /// shape gives at least one slot, or more than one slot in a
    /// partition's `SUB` (7.6 field 6); or a log read's place in field 6
    /// beside a start of its own.
    BadCursor,
    /// An ask whose count of writes does not fit its kind (SHAPES 7.5 field
    /// 13): 1 for a write, 0 for a call and a hint, in slice 1; a write's or
    /// a call's call id of 0 (field 19, a count of attempts from 1); a
    /// `SUB`'s partition key of more than one step, or its log read's
    /// lens of more than two row steps or count back of 0 (7.6); a
    /// picture's part of no row that is not its last; a `DELTA` of no
    /// run, or with a run of no record; or a `HELLO`'s code hash from a
    /// client or a directory's own, or its fold version from any but a
    /// member (7.3 fields 8 and 9).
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
    /// An op's bytes (SHAPES 7.5 field 16) not in their one form: a kind
    /// other than 1 to 6, a bounds byte of 0 or with a bit other than 0 and
    /// 1, or an op on a change that is not an update with no `at`; or a
    /// touch (kind 6) on a field path, with a value other than `undefined`,
    /// or in a hand-in.
    BadOp,
    /// A room write (SHAPES 7.5 field 14 with more-flags bit 6;
    /// spec/SURFACE.md 5.9) not in its one form: a row key of more steps
    /// than one (one of none is [`Refused::EmptyKey`], as any write's is),
    /// a field path, `at` or an insert, an update whose value is not an
    /// object, a guard other than none, or a room write in a batch; or a
    /// hand-in's change that is a room write, since a handler's room write
    /// is an own ask.
    BadRoom,
    /// A write's ttl (SHAPES 7.5 field 20; spec/SURFACE.md 5.13 pick 8) not
    /// in its one form: 0, or 2^53 and more, or a ttl on a remove, an
    /// insert or a change with `at`. In a record, an end with no length
    /// after it (field 15, the ttl it came from), or a length of 0 or of
    /// 2^53 and more (SHAPES 5.2).
    BadTtl,
    /// Slice 2's: a list the shape says rises strictly that does not, or
    /// a peer named in two lists that share no peer: a snapshot's voters
    /// or learners, or a peer among both (SHAPES 7.4 `SNAPSHOT`, 9 field
    /// 5); a `HINT`'s groups and a `HELLO`'s fold versions (7.3); a group
    /// record's voters, learners or placement, the members record's
    /// members, a recover's kept copies or a placement record's peers (8).
    BadList,
    /// Slice 2's: a group record whose fields do not fit its kind (SHAPES
    /// 8, "The group record's kinds"): a founding with no voter, an empty
    /// placement or an `at` that is not 0; a first placement with anything
    /// but its placement, or an empty one; an update with no voter, no
    /// leader hint, an empty placement, a preferred member or an `at` of 0;
    /// a lead hint with anything but a preferred member, or none.
    BadGroup,
}
