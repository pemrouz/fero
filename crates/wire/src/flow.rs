//! The flow family (SHAPES 7.6): `SUB`, `SNAP`, `DELTA`, `END` and `CREDIT`.
//!
//! **`SUB`**: the sub number (`varint`), the resource id (`id16`), the
//! selector kind (`u8`), the mode (`u8`), the group number (`u16`), the
//! cursor's slots (3.3 fields 4 to 6, empty for "from now") or, with flag
//! bit 1, a place in the group's log (3.3 field 8), then the
//! selector's body: for kinds 2 and 3, a partition's key as 5.1's row-key
//! list of exactly one step, the partition (`record-key.1`), for kind 3 also
//! of two, one row of a room; for kind 4, a log read's. Flag bit 0 is a
//! fresh read's; bit 2, of a live link that resumes, asks for the word; bit
//! 3 makes a log read a past's. A whole link and a root's log read name a
//! place alone, never slots, and a whole link's has a count of 0. Selector
//! kinds read here (11.8): 1 the whole resource, 2 one partition's link
//! (since V5-49 item 3), 3 a one-time read and 4 a log read over a link;
//! modes 1 `state` and 2 `log`. Kinds 2 and 3 are state mode alone, kind 4
//! log mode alone; kind 1 in log mode is the reader in a server's own
//! process (spec/LOG.md pick 1). A partition's cursor names its slot alone
//! (7.6 field 6), so it holds one slot at most, checked as the cursor is
//! read; whether that slot is the partition's is `flow`'s to check, which
//! knows the group's count of slots.
//!
//! **A log read's body** (selector 4): its lens as a key's two lists (5.1),
//! a row key of 0 to 2 steps, then a field path, which a row key of none
//! cannot hold; its start, a `u8` and what it names: 0 after field 6's
//! place, or now with none there, 1 `'earliest'`, 2 a version (a position),
//! 3 a count back of 1 or more (`varint`), 4 a time (`varint`, ms since
//! 1970); then its end, a `u8`: 0 none, 1 a place as field 6's slots, none
//! for now, 2 a version, 3 a time, 4 a place in the group's log. A version
//! or a count back on the root's lens is [`Refused::BadCode`]; slots in
//! field 6 beside starts 1, 2 and 4, and a place there beside any start but
//! 0, [`Refused::BadCursor`]. On the root slots are no place, there or as
//! its end: they are now, no older than they say. A past's (flag bit 3,
//! spec/PAST.md pick 9) begins early enough that the lens's value before
//! the start is known, and its end of none is where the start is; it
//! reads one partition, so the root's lens is [`Refused::EmptyKey`].
//!
//! **`SNAP`**, a picture: the sub number, the format (`u16`, 1), the part
//! in the flags (bit 0 first, bit 1 last, bit 2 cut, bit 3 piece), the
//! picture's place (3.3 fields 4 to 6) with the last part only, and with
//! bit 4, a whole resource's, first the position of the group's last entry
//! applied, then the slots something was written to, or none; the count
//! of rows (`u32`, fixed so a writer fills it in last, as a batch's count),
//! with bit 3 the piece that goes on a row cut before (`bytes`, one byte
//! or more), then each row: its key (a row-key list), its version (a
//! position) and its bytes (`bytes` holding one value). With bit 2 the
//! last row is cut: its key, its version, the row's whole length
//! (`varint`, at most [`ROW_CAP`]), then its first piece (`bytes`, one byte
//! or more, shorter than the whole). The count counts the rows that begin
//! in the part, a cut row among them, and is at least 1 but in the last
//! part and in a part with a piece. A row is cut only when it does not fit
//! a part, so no message passes the frame cap (question 27; client DESIGN
//! 2.10); its pieces come in order, each at the start of the next part,
//! and the reader joins them before it puts the row in. A part of a piece
//! alone, flagged both, goes on past it. No row is cut before the first
//! part, and the last part never ends inside a row. Those checks across
//! parts, that the pieces follow a cut and come to the whole length
//! exactly, and that the joined bytes hold one value, are the reader's:
//! this reader reads one message.
//!
//! **`DELTA`**: the sub number, the slots touched (3.3 fields 4 to 6, at
//! least one), the count of runs (`varint`, at least one), then each run: a
//! time step (`varint`, milliseconds), a count of records (`varint`, at
//! least one, since a run is one batch and a leader seals no batch of no
//! record), with flag bit 0, a whole resource's, its entry's index in the
//! group's log (the first run's whole, a later one's the step from the run
//! before) and the records, as 5.2, the log's own bytes.
//!
//! **`END`**: the sub number, the code (`u8`): `moved` (141), `expired`
//! (104), `retry` (142), `end` (143), `backpressure` (72), `bad-cursor`
//! (105), `redeployed` (106) or `view-too-big` (107); where (`text`) with
//! `moved`; the earliest place still kept (3.3 fields 4 to 6, at least one
//! slot, or with flag bit 0 an entry's position) with `expired`.
//!
//! **`CREDIT`**, a client's pacing of its link (spec/SURFACE.md 5.19,
//! pick 1) or of one log reader on it (spec/LOG.md pick 8): the sub
//! number, 0 for the link's, then a count of bytes (`varint`, 0 or more).
//! The first of each is its window; each later one frees bytes. No flag.
//!
//! Each reader takes the whole body ([`Refused::Trailing`]) and refuses by
//! name a code its field does not name ([`Refused::BadCode`]), a row key
//! with no step ([`Refused::EmptyKey`]), a partition's key of more than one
//! step, a one-time read's or a lens's of more than two, a count back of 0,
//! and a `DELTA` of no run or with a run of no record ([`Refused::BadCount`]);
//! the slots read as [`Reader::slots`] says, and a partition's cursor of
//! more than one slot is [`Refused::BadCursor`].
//! Records are read strictly, as [`Reader::record`] reads them, and a
//! picture's row's value strictly or, with no room for keys given, by its
//! structure. Either way a record kind, change type or value tag a reader
//! must understand and does not stops the read
//! ([`Refused::MustUnderstand`]), and the caller decides what a subscriber
//! does then (11.11 rule 4).
//!
//! The writers put a message in place in a frame's buffer. A picture's
//! message is begun ([`begin_snap`]), its rows appended as they come
//! ([`put_row`]), then ended with [`end_snap`], which fills in the count of
//! rows, so a server need not hold a part's rows before it writes them. A
//! `DELTA`'s message is begun ([`begin_delta`]), its runs appended
//! ([`put_run`] and the records' bytes), then ended with
//! [`crate::frame::end_message`], which counts any records spliced in from a
//! part several frames share ([`crate::frame::Splice`]).
//! A run's time step is each subscription's own (the writer time less the
//! last one sent on it, 7.6 field 4), so a fan-out writes the step and the
//! count in each subscriber's own bytes, and shares only the run's records,
//! the batch's records as the log holds them, the same bytes for every
//! subscriber of the group, as one part.

use alloc::vec::Vec;

use crate::change::{put_key, put_steps, Step, Steps};
use crate::code;
use crate::cursor::{put_place, put_slots, Empty, Place, Slots};
use crate::frame::{begin_message, end_message, CREDIT, DELTA, END, SNAP, SUB};
use crate::num::{ix64, len64, put_u16, put_u32, put_varint, Reader};
use crate::record::Record;
use crate::text::{put_bytes, put_text};
use crate::value::{Check, Keys};
use crate::version::{put_position, Version};
use crate::Refused;

/// Selector kind 1: the whole resource.
pub const WHOLE: u8 = 1;
/// Selector kind 2: one partition's link, in state mode (11.8; V5-49 item
/// 3).
pub const PARTITION: u8 = 2;
/// Selector kind 3: a one-time read of one partition, or of one row of a
/// room, in state mode.
pub const ONE_READ: u8 = 3;
/// Selector kind 4: a log read over a link, in log mode (spec/LOG.md pick
/// 1).
pub const LOG_READ: u8 = 4;
/// Mode 1: `state`, a picture, then changes.
pub const STATE: u8 = 1;
/// Mode 2: `log`, records from a place.
pub const LOG: u8 = 2;
/// Picture format 1: rows as key, version and bytes (11.9).
pub const ROWS: u16 = 1;
/// `SNAP`'s flag bit 0: the picture's first part.
pub const FIRST: u8 = 1;
/// `SNAP`'s flag bit 1: the picture's last part, which carries its place.
pub const LAST: u8 = 1 << 1;
/// `SNAP`'s flag bit 2: the part ends inside a row, cut after its first
/// piece or, with no row begun in the part, after its leading piece.
pub const CUT: u8 = 1 << 2;
/// `SNAP`'s flag bit 3: the part begins with the next piece of a row cut
/// before.
pub const PIECE: u8 = 1 << 3;
/// `SNAP`'s flag bit 4: a whole resource's place, with the last part: an
/// entry of the group's log, then the slots something was written to.
pub const SNAP_AT: u8 = 1 << 4;
/// `SUB`'s flag bit 0: a one-time read asked fresh (`get.3`; V5-107).
pub const FRESH: u8 = 1;
/// `SUB`'s flag bit 1: field 6 is a place in the group's log (V5-110).
pub const SUB_AT: u8 = 1 << 1;
/// `SUB`'s flag bit 2: a live link that resumes from its place asks for
/// the word, a [`Delta`] of nothing, once all past it has gone (V5-116).
pub const SUB_WORD: u8 = 1 << 2;
/// `SUB`'s flag bit 3: a log read that is a past's (`past-reader.1`).
pub const SUB_PAST: u8 = 1 << 3;
/// `DELTA`'s flag bit 0: a whole resource's, each run with its index.
pub const DELTA_AT: u8 = 1;
/// `END`'s flag bit 0: its earliest place is an entry of the group's log.
pub const END_AT: u8 = 1;
/// The largest row, in bytes: 64 MiB (SHAPES 1). A cut row's whole length
/// past it does not decode.
pub const ROW_CAP: u64 = 1 << 26;

/// The codes an `END` brings, beside [`code::END`] (SHAPES 7.6).
pub use crate::code::{BACKPRESSURE, BAD_CURSOR, DROPPED, EXPIRED, MOVED, REDEPLOYED, RETRY, VIEW_TOO_BIG};

/// A `SUB`, read strictly, or to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sub<'a> {
    /// Field 1.
    pub sub: u64,
    /// Field 2.
    pub resource: [u8; 16],
    /// Field 3: 1 to 4.
    pub selector: u8,
    /// Field 4: 1 or 2.
    pub mode: u8,
    /// Field 5.
    pub group: u16,
    /// Field 6: the cursor's slots; none for "from now". For selector kind
    /// 2, one slot at most.
    pub cursor: Slots<'a>,
    /// Field 6 with flag bit 1: a place in the group's log.
    pub at: Option<Place>,
    /// Flag bit 0: a one-time read asked fresh.
    pub fresh: bool,
    /// Flag bit 2: it asks for the word.
    pub word: bool,
    /// Flag bit 3: a log read that is a past's.
    pub past: bool,
    /// Field 7: for selector kinds 2 and 3, the partition's key, one step;
    /// for kind 3 also a row's in a room, two.
    pub key: Option<Steps<'a>>,
    /// Field 7: for selector kind 4, the log read's body.
    pub log: Option<LogBody<'a>>,
}

/// A log read's body as a [`Sub`] holds it: read and checked with the
/// `SUB`, and kept as its bytes, so a `Sub` stays small for the inputs
/// that carry one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogBody<'a>(&'a [u8]);

impl<'a> LogBody<'a> {
    /// The body's lens, start and end. Its start beside field 6's place
    /// was checked with the `SUB`.
    ///
    /// # Errors
    /// None: the `SUB`'s read checked the bytes; a refusal is still named,
    /// as a read never panics.
    pub fn read(self) -> Result<LogRead<'a>, Refused> {
        Reader::new(self.0).log_read(None)
    }
}

/// Where a log read starts (spec/LOG.md pick 1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    /// 0: after field 6's place; with no slot there, now.
    Place,
    /// 1: all the log keeps.
    Earliest,
    /// 2: at the commit that holds this version.
    Version(Version),
    /// 3: this many commits back, 1 or more, from field 6's place or now.
    Back(u64),
    /// 4: a writer time, ms since 1970.
    Time(u64),
}

/// Where a log read ends: `P` is a place, as read ([`At`]) or to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Until<P> {
    /// 0: nowhere; the reader goes on.
    Never,
    /// 1: a place, its slots drawn as field 6's, none for now; 4: a place
    /// in the group's log.
    Place(P),
    /// 2: after the commit that holds this version.
    Version(Version),
    /// 3: a writer time, ms since 1970.
    Time(u64),
}

/// Where a reader is: field 6 to write, a log read's end, or an `END`'s
/// earliest place, whose entry has no count. `S` is its slots.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At<S> {
    /// Its slots, each with its position; none for "from now".
    Slots(S),
    /// Its place in the group's log.
    Entry(Place),
}

/// Slots to write, each with its position.
pub type Places<'a> = &'a [(u16, Version)];

/// A log read's body, read strictly: its lens's row key and field path,
/// its start and its end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LogRead<'a> {
    /// The lens's row key: none for the root, one step for a partition or
    /// a row at depth 1, two for a row at depth 2.
    pub rows: Steps<'a>,
    /// The lens's field path inside its row.
    pub path: Steps<'a>,
    /// Its start.
    pub start: Start,
    /// Its end.
    pub end: Until<At<Slots<'a>>>,
}

/// Appends a `SUB` message's head, fields 1 to 6; gives where it starts.
fn begin_sub(
    out: &mut Vec<u8>,
    sub: u64,
    resource: &[u8; 16],
    selector: u8,
    mode: u8,
    group: u16,
    from: At<Places<'_>>,
) -> u64 {
    let at = begin_message(out, SUB, if matches!(from, At::Entry(_)) { SUB_AT } else { 0 });
    put_varint(out, sub);
    out.extend_from_slice(resource);
    out.push(selector);
    out.push(mode);
    put_u16(out, group);
    match from {
        At::Slots(cursor) => put_slots(out, cursor),
        At::Entry(p) => put_place(out, p),
    }
    at
}

/// Appends a `SUB` message: `cursor` as its slots, `key` for selector kinds
/// 2 and 3. It writes what it is given; the read is the check.
///
/// # Errors
/// As [`end_message`].
#[allow(clippy::too_many_arguments)]
pub fn put_sub(
    out: &mut Vec<u8>,
    sub: u64,
    resource: &[u8; 16],
    selector: u8,
    mode: u8,
    group: u16,
    cursor: &[(u16, Version)],
    key: Option<&[Step<'_>]>,
) -> Result<(), Refused> {
    let at = begin_sub(out, sub, resource, selector, mode, group, At::Slots(cursor));
    if let Some(steps) = key {
        put_steps(out, steps);
    }
    end_message(out, at, 0)
}

/// Appends a whole link's `SUB` (selector kind 1, state mode) from a place
/// in the group's log.
///
/// # Errors
/// As [`end_message`].
pub fn put_whole(out: &mut Vec<u8>, sub: u64, resource: &[u8; 16], group: u16, at: Place) -> Result<(), Refused> {
    let at = begin_sub(out, sub, resource, WHOLE, STATE, group, At::Entry(at));
    end_message(out, at, 0)
}

/// Appends a log read's `SUB` (selector kind 4, log mode): `from` as its
/// field 6, then its body, the lens's row key and field path, `start` and
/// `end`. It writes what it is given; the read is the check.
///
/// # Errors
/// As [`end_message`].
#[allow(clippy::too_many_arguments)]
pub fn put_log_read(
    out: &mut Vec<u8>,
    sub: u64,
    resource: &[u8; 16],
    group: u16,
    from: At<Places<'_>>,
    lens: (&[Step<'_>], &[Step<'_>]),
    start: Start,
    end: Until<At<Places<'_>>>,
) -> Result<(), Refused> {
    let at = begin_sub(out, sub, resource, LOG_READ, LOG, group, from);
    put_key(out, lens.0, lens.1);
    match start {
        Start::Place => out.push(0),
        Start::Earliest => out.push(1),
        Start::Version(v) => put_coded(out, 2, |o| put_position(o, v)),
        Start::Back(n) => put_coded(out, 3, |o| put_varint(o, n)),
        Start::Time(ms) => put_coded(out, 4, |o| put_varint(o, ms)),
    }
    match end {
        Until::Never => out.push(0),
        Until::Place(At::Slots(p)) => put_coded(out, 1, |o| put_slots(o, p)),
        Until::Place(At::Entry(p)) => put_coded(out, 4, |o| put_place(o, p)),
        Until::Version(v) => put_coded(out, 2, |o| put_position(o, v)),
        Until::Time(ms) => put_coded(out, 3, |o| put_varint(o, ms)),
    }
    end_message(out, at, 0)
}

/// Appends a code, then what `put` writes after it.
fn put_coded(out: &mut Vec<u8>, code: u8, put: impl FnOnce(&mut Vec<u8>)) {
    out.push(code);
    put(out);
}

/// A row key's list that names a row: at least one step.
pub(crate) fn row_key<'a>(r: &mut Reader<'a>) -> Result<Steps<'a>, Refused> {
    let mut c = *r;
    let key = c.steps()?;
    if key.left() == 0 {
        return Err(Refused::EmptyKey);
    }
    *r = c;
    Ok(key)
}

impl<'a> Reader<'a> {
    /// A log read's body, with the `SUB`'s field 6 beside it to check: how
    /// many slots it names, or none for a place in the group's log.
    fn log_read(&mut self, beside: Option<Option<u64>>) -> Result<LogRead<'a>, Refused> {
        let mut r = *self;
        let rows = r.steps()?;
        // A lens names the root, a partition or a row (spec/LOG.md pick 1).
        if rows.left() > 2 {
            return Err(Refused::BadCount);
        }
        let path = r.steps()?;
        // A field lies inside a row.
        if rows.left() == 0 && path.left() > 0 {
            return Err(Refused::EmptyKey);
        }
        // A version and a count back name one partition's commits; a place
        // in field 6 beside a start that names its own would be a second
        // start. A count back starts from a slot's.
        let root = rows.left() == 0;
        let code = r.u8()?;
        if code > 4 || (root && matches!(code, 2 | 3)) {
            return Err(Refused::BadCode);
        }
        let second = match beside {
            Some(Some(slots)) => slots > 0 && matches!(code, 1 | 2 | 4),
            Some(None) => code != 0,
            None => false,
        };
        if second {
            return Err(Refused::BadCursor);
        }
        let start = match code {
            0 => Start::Place,
            1 => Start::Earliest,
            2 => Start::Version(r.position()?),
            3 => match r.varint()? {
                0 => return Err(Refused::BadCount),
                n => Start::Back(n),
            },
            _ => Start::Time(r.varint()?),
        };
        let code = r.u8()?;
        if code > 4 || (root && code == 2) {
            return Err(Refused::BadCode);
        }
        let end = match code {
            0 => Until::Never,
            1 => Until::Place(At::Slots(r.slots(Empty::Allowed)?)),
            2 => Until::Version(r.position()?),
            3 => Until::Time(r.varint()?),
            _ => Until::Place(At::Entry(r.place()?)),
        };
        *self = r;
        Ok(LogRead { rows, path, start, end })
    }
}

/// Reads a `SUB`'s flags and body.
///
/// # Errors
/// In the order the fields are read: [`Refused::BadCode`] for a selector
/// kind other than 1 to 4, a mode other than 1 or 2, a partition's link or
/// a one-time read in log mode, or a log read in state mode;
/// [`Refused::BadFlags`] for bit 0 beside any selector but a one-time
/// read's, bit 1 beside any but a whole link's or a log read's, bit 2
/// beside any but a whole link's or a partition's, or bit 3 beside any but
/// a log read's; as [`Reader::slots`] or [`Reader::place`] for the cursor;
/// [`Refused::BadCursor`] for a whole link's that names a slot, a
/// partition's link's that names more than one, or bit 2 beside none, and
/// [`Refused::BadCount`]
/// for a whole link's place read in part;
/// [`Refused::EmptyKey`] for a partition's key with no step,
/// [`Refused::BadCount`] for one of more than one step, or a one-time
/// read's of more than two; a log read's body as the module's head says;
/// [`Refused::Trailing`]; and as the readers of each field.
pub fn sub(flags: u8, body: &[u8]) -> Result<Sub<'_>, Refused> {
    let mut r = Reader::new(body);
    let sub = r.varint()?;
    let resource = r.take16()?;
    let selector = r.u8()?;
    let mode = r.u8()?;
    let fits = match selector {
        WHOLE => matches!(mode, STATE | LOG),
        PARTITION | ONE_READ => mode == STATE,
        LOG_READ => mode == LOG,
        _ => false,
    };
    if !fits {
        return Err(Refused::BadCode);
    }
    let whole = selector == WHOLE && mode == STATE;
    let fresh = flags & FRESH != 0;
    let word = flags & SUB_WORD != 0;
    let past = flags & SUB_PAST != 0;
    if (fresh && selector != ONE_READ)
        || (flags & SUB_AT != 0 && !whole && selector != LOG_READ)
        || (word && !whole && selector != PARTITION)
        || (past && selector != LOG_READ)
    {
        return Err(Refused::BadFlags);
    }
    let group = r.u16()?;
    let at = if flags & SUB_AT != 0 { Some(r.place()?) } else { None };
    let cursor = if at.is_none() { r.slots(Empty::Allowed)? } else { Slots::NONE };
    // A whole link's place is the group's log's alone, and a picture is
    // never of part of an entry. A partition's cursor names the partition's
    // slot alone (7.6 field 6); a one-time read's is not limited.
    // The word is asked by a link that has a place.
    if (whole && cursor.left() > 0)
        || (selector == PARTITION && cursor.left() > 1)
        || (word && at.is_none() && cursor.left() == 0)
    {
        return Err(Refused::BadCursor);
    }
    if whole && at.is_some_and(|p| p.count > 0) {
        return Err(Refused::BadCount);
    }
    // A partition's key is exactly one step, the partition (7.6 field 7,
    // `record-key.1`); a one-time read may name one row of a room.
    let key = if matches!(selector, PARTITION | ONE_READ) { Some(row_key(&mut r)?) } else { None };
    if key.is_some_and(|k| k.left() > if selector == ONE_READ { 2 } else { 1 }) {
        return Err(Refused::BadCount);
    }
    let log = if selector == LOG_READ {
        let from = r;
        let l = r.log_read(Some(at.is_none().then(|| cursor.left())))?;
        if past && l.rows.left() == 0 {
            return Err(Refused::EmptyKey);
        }
        Some(LogBody(r.since(from)))
    } else {
        None
    };
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    Ok(Sub { sub, resource, selector, mode, group, cursor, at, fresh, word, past, key, log })
}

/// Where a `SNAP` begun by [`begin_snap`] starts in its buffer, and where
/// its count of rows goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnapAt {
    /// The message's first byte.
    pub message: u64,
    /// The count of rows (field 5), filled by [`end_snap`].
    pub count: u64,
}

/// Begins a `SNAP` message and appends its head: the sub number, format 1,
/// `part`, the flags that say which part it is ([`FIRST`], [`LAST`],
/// [`CUT`] and [`PIECE`]), the place with the last part alone (`at`, a whole
/// resource's entry, then the slots `place`), and room for the count of
/// rows. The caller appends, in order, the leading piece with [`PIECE`]
/// ([`put_piece`]), the rows as they come ([`put_row`]), and with [`CUT`]
/// the cut row last ([`put_cut_row`]), then ends the message with
/// [`end_snap`].
pub fn begin_snap(out: &mut Vec<u8>, sub: u64, part: u8, at: Option<Version>, place: &[(u16, Version)]) -> SnapAt {
    let last = part & LAST != 0;
    let at = at.filter(|_| last);
    let message = begin_message(out, SNAP, part | if at.is_some() { SNAP_AT } else { 0 });
    put_varint(out, sub);
    put_u16(out, ROWS);
    if let Some(at) = at {
        put_position(out, at);
    }
    if last {
        put_slots(out, place);
    }
    let count = len64(out);
    put_u32(out, 0);
    SnapAt { message, count }
}

/// Ends a `SNAP` begun at `at`: fills in its count of rows, `rows`, then
/// its length.
///
/// # Errors
/// [`Refused::BadLength`] when no picture's head is at `at`, or the body
/// passes a `u32`'s count of bytes.
pub fn end_snap(out: &mut [u8], at: SnapAt, rows: u32) -> Result<(), Refused> {
    let field = out.get_mut(ix64(at.count)..ix64(at.count + 4)).ok_or(Refused::BadLength)?;
    field.copy_from_slice(&rows.to_le_bytes());
    end_message(out, at.message, 0)
}

/// Appends one row of a picture: its key (a row-key list's bytes, as
/// [`Steps::bytes`] gives them), its version, and its value's bytes as
/// `bytes`.
pub fn put_row(out: &mut Vec<u8>, key: &[u8], version: Version, value: &[u8]) {
    out.extend_from_slice(key);
    put_position(out, version);
    put_bytes(out, value);
}

/// Appends the piece that goes on a row cut before, as `bytes`: it goes
/// first in a part flagged [`PIECE`], before its rows. It holds one byte
/// or more.
pub fn put_piece(out: &mut Vec<u8>, piece: &[u8]) {
    put_bytes(out, piece);
}

/// Appends a cut row, last in a part flagged [`CUT`]: its key (a row-key
/// list's bytes), its version, its whole length in bytes, `whole`, then its
/// first piece as `bytes`, one byte or more and shorter than `whole`.
pub fn put_cut_row(out: &mut Vec<u8>, key: &[u8], version: Version, whole: u64, piece: &[u8]) {
    out.extend_from_slice(key);
    put_position(out, version);
    put_varint(out, whole);
    put_bytes(out, piece);
}

/// One row of a picture, read strictly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Row<'a> {
    /// The row's key.
    pub key: Steps<'a>,
    /// Its version.
    pub version: Version,
    /// Its value's bytes; for a cut row, its first piece alone.
    pub value: &'a [u8],
    /// For a cut row, its whole length in bytes, which its pieces come to.
    pub whole: Option<u64>,
}

/// A picture's rows, read strictly, as a walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rows<'a> {
    left: u64,
    /// Whether the last row is cut.
    cut: bool,
    r: Reader<'a>,
}

impl<'a> Rows<'a> {
    /// How many rows are left to walk.
    #[must_use]
    pub const fn left(&self) -> u64 {
        self.left
    }
}

impl<'a> Iterator for Rows<'a> {
    type Item = Row<'a>;

    fn next(&mut self) -> Option<Row<'a>> {
        if self.left == 0 {
            return None;
        }
        let row = if self.cut && self.left == 1 { self.r.cut_row() } else { self.r.snap_row(None) };
        let row = row.ok()?;
        self.left -= 1;
        Some(row)
    }
}

impl<'a> Reader<'a> {
    /// One row: its key, version and bytes, which hold exactly one value,
    /// read strictly with `keys`, or by its structure without.
    fn snap_row(&mut self, keys: Option<&mut Keys>) -> Result<Row<'a>, Refused> {
        let mut r = *self;
        let key = row_key(&mut r)?;
        let version = r.position()?;
        let value = r.bytes()?;
        let mut v = Reader::new(value);
        match keys {
            Some(keys) => v.value(keys)?,
            None => v.skip_value()?,
        };
        if !v.is_done() {
            return Err(Refused::Trailing);
        }
        *self = r;
        Ok(Row { key, version, value, whole: None })
    }

    /// A cut row: its key, version, whole length and first piece. Its bytes
    /// are not read as a value, since the piece holds only part of one.
    fn cut_row(&mut self) -> Result<Row<'a>, Refused> {
        let mut r = *self;
        let key = row_key(&mut r)?;
        let version = r.position()?;
        let whole = r.varint()?;
        if whole > ROW_CAP {
            return Err(Refused::TooBig);
        }
        // A piece holds a byte or more, and a row whose first piece holds
        // it whole is no cut row: the whole row's form is its one form. The
        // piece's length says so before its bytes are taken.
        let n = r.varint()?;
        if n == 0 || n >= whole {
            return Err(Refused::BadLength);
        }
        let value = r.take(n)?;
        *self = r;
        Ok(Row { key, version, value, whole: Some(whole) })
    }
}

/// A `SNAP`, read strictly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Snap<'a> {
    /// Field 1.
    pub sub: u64,
    /// Field 3, flag bit 0.
    pub first: bool,
    /// Field 3, flag bit 1.
    pub last: bool,
    /// Field 3, flag bit 2: the last row is cut.
    pub cut: bool,
    /// Field 4 with flag bit 4: a whole resource's entry.
    pub at: Option<Version>,
    /// Field 4's slots, with the last part.
    pub place: Option<Slots<'a>>,
    /// With flag bit 3, the piece that goes on the row cut before.
    pub piece: Option<&'a [u8]>,
    /// The count and the rows.
    pub rows: Rows<'a>,
}

/// Reads a `SNAP`'s body and flags. `keys` is the room the rows' values
/// keep a wide object's keys in.
///
/// # Errors
/// [`Refused::BadFlags`] for a first part with a leading piece, a last
/// part that ends inside a row, or an entry with a part not the last;
/// [`Refused::BadCode`] for a format other than 1; as [`Reader::position`]
/// for the entry and [`Reader::slots`] for the slots, at least one but
/// beside an entry; [`Refused::BadCount`] for a part of no row and no piece that is
/// not the last; [`Refused::BadLength`] for a piece of no byte, or a cut
/// row's first piece as long as its whole length or longer;
/// [`Refused::TooBig`] for a whole length past [`ROW_CAP`];
/// [`Refused::EmptyKey`] for a row key with no step; [`Refused::Trailing`]
/// for a row's bytes that hold more than one value, or bytes after the
/// last row; and as the readers of each field. The checks across parts
/// are the reader's (the module's head).
pub fn snap<'a>(flags: u8, body: &'a [u8], keys: &mut Keys) -> Result<Snap<'a>, Refused> {
    let (first, last, cut, piece) = (flags & FIRST != 0, flags & LAST != 0, flags & CUT != 0, flags & PIECE != 0);
    // No row is cut before the first part, and the last never ends inside
    // one: the picture holds every row whole once joined.
    let placed = flags & SNAP_AT != 0;
    if (first && piece) || (last && cut) || (placed && !last) {
        return Err(Refused::BadFlags);
    }
    let mut r = Reader::new(body);
    let sub = r.varint()?;
    if r.u16()? != ROWS {
        return Err(Refused::BadCode);
    }
    let at = if placed { Some(r.position()?) } else { None };
    let place = if last { Some(r.slots(if placed { Empty::Allowed } else { Empty::Refused })?) } else { None };
    let count = u64::from(r.u32()?);
    // A part that is not the last holds a row or a piece: one of neither
    // says nothing, and a picture with or without it would be two forms.
    // The last part may hold none, since its place still says where the
    // picture stands. So a cut part of no row holds a piece: a row goes on
    // past it.
    if count == 0 && !last && !piece {
        return Err(Refused::BadCount);
    }
    let lead = if piece {
        let n = r.varint()?;
        if n == 0 {
            return Err(Refused::BadLength);
        }
        Some(r.take(n)?)
    } else {
        None
    };
    let from = r;
    for i in 0..count {
        if cut && i + 1 == count {
            r.cut_row()?;
        } else {
            r.snap_row(Some(keys))?;
        }
    }
    let rows = Rows { left: count, cut: cut && count > 0, r: Reader::new(r.since(from)) };
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    Ok(Snap { sub, first, last, cut, at, place, piece: lead, rows })
}

/// Begins a `DELTA` message and appends its head: the sub number, the
/// slots touched and the count of runs; gives where the message starts.
/// The caller appends each run ([`put_run`], then its records) and ends
/// the message. With `whole`, each run says its entry's index.
pub fn begin_delta(out: &mut Vec<u8>, sub: u64, whole: bool, touched: &[(u16, Version)], runs: u64) -> u64 {
    let at = begin_delta_of(out, sub, whole);
    put_delta_head(out, touched, runs);
    at
}

/// Begins a `DELTA` message and appends its sub number alone; gives where
/// the message starts. The rest of its head ([`put_delta_head`]) and its
/// runs follow, written here or kept from another subscription's.
pub fn begin_delta_of(out: &mut Vec<u8>, sub: u64, whole: bool) -> u64 {
    let at = begin_message(out, DELTA, if whole { DELTA_AT } else { 0 });
    put_varint(out, sub);
    at
}

/// Appends the rest of a `DELTA`'s head, after its sub number: the slots
/// touched and the count of runs.
pub fn put_delta_head(out: &mut Vec<u8>, touched: &[(u16, Version)], runs: u64) {
    put_slots(out, touched);
    put_varint(out, runs);
}

/// Appends a run's head: its time step, its count of records and, in a
/// whole resource's `DELTA`, its index: the first run's whole, a later
/// one's the step from the run before. The records follow, as the log's own
/// bytes.
pub fn put_run(out: &mut Vec<u8>, time_step: u64, count: u64, index: Option<u64>) {
    put_varint(out, time_step);
    put_varint(out, count);
    if let Some(index) = index {
        put_varint(out, index);
    }
}

/// One run of a `DELTA`, read strictly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Run<'a> {
    /// The run's time step, milliseconds.
    pub time_step: u64,
    /// How many records it holds.
    pub count: u64,
    /// In a whole resource's `DELTA`, its entry's index in the group's log;
    /// 0 in any other.
    pub index: u64,
    /// The records' bytes, each read strictly.
    pub bytes: &'a [u8],
}

impl<'a> Run<'a> {
    /// The run's records, walked by their structure: the read checked them.
    #[must_use]
    pub const fn records(&self) -> RunRecords<'a> {
        RunRecords { left: self.count, r: Reader::new(self.bytes) }
    }
}

/// A run's records, as a walk.
#[derive(Clone, Copy, Debug)]
pub struct RunRecords<'a> {
    left: u64,
    r: Reader<'a>,
}

impl<'a> Iterator for RunRecords<'a> {
    type Item = Record<'a>;

    fn next(&mut self) -> Option<Record<'a>> {
        if self.left == 0 {
            return None;
        }
        let rec = self.r.record_as(Check::Structure).ok()?;
        self.left -= 1;
        Some(rec)
    }
}

/// A `DELTA`'s runs, as a walk.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Runs<'a> {
    left: u64,
    /// The index of the run before, in a whole resource's `DELTA`.
    after: Option<u64>,
    r: Reader<'a>,
}

impl<'a> Iterator for Runs<'a> {
    type Item = Run<'a>;

    fn next(&mut self) -> Option<Run<'a>> {
        if self.left == 0 {
            return None;
        }
        let run = self.r.delta_run(self.after, None).ok()?;
        self.left -= 1;
        self.after = self.after.map(|_| run.index);
        Some(run)
    }
}

impl<'a> Reader<'a> {
    /// One run: its time step, its count, its index with `after`, the index
    /// before it, and its records, read strictly with `keys`, or by their
    /// structure without.
    fn delta_run(&mut self, after: Option<u64>, mut keys: Option<&mut Keys>) -> Result<Run<'a>, Refused> {
        let mut r = *self;
        let time_step = r.varint()?;
        let count = r.varint()?;
        // A run is one batch, and a leader seals no batch of no record
        // (SHAPES 5.3 field 7): a run of none would be a second form of
        // the same `DELTA` without it.
        if count == 0 {
            return Err(Refused::BadCount);
        }
        // Two runs are two entries, so an index rises; none is 0.
        let index = match after {
            None => 0,
            Some(after) => {
                let step = r.varint()?;
                after.checked_add(step).filter(|_| step > 0).ok_or(Refused::BadCount)?
            }
        };
        let first = r;
        for _ in 0..count {
            match keys.as_deref_mut() {
                Some(keys) => r.record(keys)?,
                None => r.record_as(Check::Structure)?,
            };
        }
        let bytes = r.since(first);
        *self = r;
        Ok(Run { time_step, count, index, bytes })
    }
}

/// A `DELTA`, read strictly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Delta<'a> {
    /// Field 1.
    pub sub: u64,
    /// Field 2: at least one slot, but in the word, which has no run
    /// either.
    pub touched: Slots<'a>,
    /// Whether it is a whole resource's, each run with its index.
    pub whole: bool,
    /// Fields 3 to 7.
    pub runs: Runs<'a>,
}

/// Reads a `DELTA`'s flags and body. `keys` is the room the records' values keep a wide object's keys in.
///
/// # Errors
/// As [`Reader::slots`] for the slots touched, which hold at least one
/// where there is a run ([`Refused::BadCursor`]); [`Refused::BadCount`] for
/// slots and no run, a run of no record, or an index's step
/// of 0 or past a `u64`; as [`Reader::record`] for each record; [`Refused::Trailing`] for bytes after the last run.
pub fn delta<'a>(flags: u8, body: &'a [u8], keys: &mut Keys) -> Result<Delta<'a>, Refused> {
    let mut r = Reader::new(body);
    let sub = r.varint()?;
    let touched = r.slots(Empty::Allowed)?;
    let count = r.varint()?;
    // No slot and no run is the word; one without the other is no `DELTA`.
    match (touched.left(), count) {
        (0, 1..) => return Err(Refused::BadCursor),
        (1.., 0) => return Err(Refused::BadCount),
        _ => {}
    }
    let first = r;
    let whole = flags & DELTA_AT != 0;
    let mut after = whole.then_some(0);
    for _ in 0..count {
        let index = r.delta_run(after, Some(keys))?.index;
        after = after.map(|_| index);
    }
    let runs = Runs { left: count, after: whole.then_some(0), r: Reader::new(r.since(first)) };
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    Ok(Delta { sub, touched, whole, runs })
}

/// An `END`, read strictly, or to write.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct End<'a> {
    /// Field 1.
    pub sub: u64,
    /// Field 2.
    pub code: u8,
    /// Field 3, with `moved`.
    pub moved_to: Option<&'a str>,
    /// Field 4, with `expired`, as slots.
    pub earliest: Option<Slots<'a>>,
    /// Field 4 with flag bit 0: a whole resource's, the last entry gone.
    pub at: Option<Version>,
}

/// Appends an `END` message: `moved_to` is written with `moved` and
/// `earliest` with `expired`, as empty when not given, and neither with
/// another code.
///
/// # Errors
/// As [`end_message`].
pub fn put_end(
    out: &mut Vec<u8>,
    sub: u64,
    code: u8,
    moved_to: Option<&str>,
    earliest: Option<At<Places<'_>>>,
) -> Result<(), Refused> {
    let earliest = (code == EXPIRED).then(|| earliest.unwrap_or(At::Slots(&[])));
    let at = begin_message(out, END, if matches!(earliest, Some(At::Entry(_))) { END_AT } else { 0 });
    put_varint(out, sub);
    out.push(code);
    if code == MOVED {
        put_text(out, moved_to.unwrap_or(""));
    }
    match earliest {
        Some(At::Slots(slots)) => put_slots(out, slots),
        Some(At::Entry(p)) => put_position(out, p.at),
        None => {}
    }
    end_message(out, at, 0)
}

/// Reads an `END`'s flags and body.
///
/// # Errors
/// [`Refused::BadCode`] for a code 7.6 does not name for `END`;
/// [`Refused::BadFlags`] for bit 0 beside any code but `expired`; as
/// [`Reader::slots`] for the earliest place, at least one slot, or
/// [`Reader::position`] for a whole resource's;
/// [`Refused::Trailing`]; and as the readers of each field.
pub fn end(flags: u8, body: &[u8]) -> Result<End<'_>, Refused> {
    let mut r = Reader::new(body);
    let sub = r.varint()?;
    let code = r.u8()?;
    if !matches!(
        code,
        MOVED | EXPIRED | RETRY | code::END | BACKPRESSURE | BAD_CURSOR | REDEPLOYED | VIEW_TOO_BIG | DROPPED
    ) {
        return Err(Refused::BadCode);
    }
    let whole = flags & END_AT != 0;
    if whole && code != EXPIRED {
        return Err(Refused::BadFlags);
    }
    let moved_to = if code == MOVED { Some(r.text()?) } else { None };
    let at = if whole { Some(r.position()?) } else { None };
    let earliest = if code == EXPIRED && !whole { Some(r.slots(Empty::Refused)?) } else { None };
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    Ok(End { sub, code, moved_to, earliest, at })
}

/// Appends a `CREDIT` message: sub `sub`, 0 for the link's, then `bytes`.
/// It writes what it is given; the read is the check.
///
/// # Errors
/// As [`end_message`].
pub fn put_credit(out: &mut Vec<u8>, sub: u64, bytes: u64) -> Result<(), Refused> {
    let at = begin_message(out, CREDIT, 0);
    put_varint(out, sub);
    put_varint(out, bytes);
    end_message(out, at, 0)
}

/// Reads a `CREDIT`'s body: its sub number, 0 for the link's, and its
/// count of bytes. It has no flag: the frame's walk refused any.
///
/// # Errors
/// [`Refused::Trailing`]; and as the readers of each field.
pub fn sub_credit(body: &[u8]) -> Result<(u64, u64), Refused> {
    let mut r = Reader::new(body);
    let sub = r.varint()?;
    let bytes = r.varint()?;
    if !r.is_done() {
        return Err(Refused::Trailing);
    }
    Ok((sub, bytes))
}

/// Reads a link's `CREDIT`, sub 0, as [`sub_credit`]: its count of bytes.
///
/// # Errors
/// [`Refused::NotZero`] for a log reader's own; as [`sub_credit`].
pub fn credit(body: &[u8]) -> Result<u64, Refused> {
    match sub_credit(body)? {
        (0, bytes) => Ok(bytes),
        _ => Err(Refused::NotZero),
    }
}
