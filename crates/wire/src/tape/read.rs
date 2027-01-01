//! The tape's strict reader: a file whole, an event, and each kind's body.
//!
//! **A torn end.** A process can stop while it writes an event. Bytes that
//! end inside an event's kind, length or body, at the very end of the file,
//! are a torn last event: [`read`] cuts them and says how many it cut, as
//! boot cuts a torn journal row (`journal.5`; RECORDER TE7). Bytes that are
//! whole but wrong are refused, wherever they are.
//!
//! **What the reader reads** (SHAPES 10.4, "One legal form"). Each call's
//! input is read as SHAPES 10.1 draws it in bytes: a listen's fields as
//! field paths, a read's operands by its form, an open's name and options
//! as text and a value. Bytes this module carries but does not read: a
//! frame (SHAPES 7.1) past its header's length, a `HELLO` body, a `SUB` or
//! `END` message past 7.2's verb and length, and the hand-in buffer. The
//! tape records them whole; the kernel's step reads them. A frame event
//! checks only that it holds one whole frame by 7.1's length, the `u32` at
//! its bytes 4 to 8: a frame with a wrong magic or checksum is still an
//! input the kernel steps on, and ends its link. A journal pointer as an
//! event of its own (kind 2), a store call (5) and a read of health (16)
//! are read too.
//!
//! **A log read** (kind 21; RECORDER TE9): what Node feeds `flow` from a
//! group's log for a reader below the ring, an input from outside the
//! kernel. Form 1 says where the log starts: its first kept index and each
//! slot's position at the cut below it, the slots strictly rising and each
//! below 4,096, as a cursor holds them, so a cut has one form. Form 2 is
//! one entry: its index and its batch by journal pointer, a count of 0
//! with a first chain number of 0 for an entry that holds none, and never
//! more than one batch. A sequence and an index are read as any `varint`:
//! whether they are a version's or the log's is `flow`'s to judge, and a
//! replay must take every input Node was given.
//!
//! The reasons a tape is refused are [`Bad`], here and not in
//! [`crate::Refused`], since only a tape has them; a field's own refusal
//! comes as [`Bad::Field`].

use super::event::{call_kind, form, log, Ends, Event, Group, Pointer};
use super::hands::hand_body;
use super::lists::{chain_list, cut_list, rising_list};
use super::part::fits;
use super::pointed::{pointed, pointed_parts};
use super::{kind, FILE_KIND, POINTED, VERSION};
use crate::file::Header;
use crate::frame::{loose_message, whole_len, END, SUB};
use crate::num::len64;
use crate::value::Keys;
use crate::{Reader, Refused};

/// Why tape bytes were refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bad {
    /// A field's own refusal: bytes that end inside a field, or a `varint`
    /// not in its one legal form.
    Field(Refused),
    /// A header whose first four bytes are not [`MAGIC`](super::MAGIC).
    Magic,
    /// A header whose file kind is not [`FILE_KIND`].
    FileKind,
    /// A header whose format version this reader cannot read.
    Version,
    /// A header whose reserved byte is not zero.
    Reserved,
    /// A header whose checksum is not the CRC of its fields 1 to 6.
    HeaderCrc,
    /// An event kind this reader does not know: 0, past [`kind::LAST`],
    /// or [`kind::RETIRED`], which SHAPES 11.10 keeps only so no later kind
    /// takes it.
    Kind,
    /// An event's body with bytes after its fields.
    Trailing,
    /// A frame event that is not one whole frame: shorter than a frame's
    /// header, or not as long as the header's length says. Of a frame in
    /// part, a part whose messages do not end with it, or past what the
    /// header's length has room for.
    NotOneFrame,
    /// A journal pointer with a count of 0 outside a log read's entry, or
    /// one of count 0 with a first chain number other than 0.
    EmptyPointer,
    /// A number past what its field holds: a marks reader's name part of
    /// 2^51 or more (SHAPES 10.1 call 6, form 5), or a journal pointer that
    /// runs past the last chain number.
    TooBig,
    /// A byte that must be 0 or 1 and is not: a listen's flag, or a pass's
    /// "one partition".
    Flag,
    /// A listen with fields while nothing listens, or a field path with no
    /// step: "the whole row" has one form, a count of 0.
    Fields,
    /// A read's form other than 1 to 5.
    Form,
    /// An open or close's code other than 1 (open) or 2 (close).
    OpenCode,
    /// A local subscription that is not one `SUB` or `END` message: another
    /// verb, or not as long as its length says.
    NotOneMessage,
    /// A log read (kind 21) of a form other than 1, 2 or 4; a cut whose
    /// slots do not rise strictly or name one past 4,095; an entry with
    /// more than one batch; or a read-back with a link or sub number other
    /// than 0, no entry, or chain numbers that do not rise strictly.
    LogRead,
    /// A boot piece that says neither that more comes, nor that it is the
    /// last, nor that the rest is not written yet; or whose first chain
    /// number is past its last, but one with no row, not before more, whose
    /// last is one less.
    Boot,
    /// A store call done (kind 5) of a form other than 1 to 3.
    Store,
    /// A save's step, or a save loaded or named (kind 29), of a form other
    /// than 1 to 3, or a run of a part other than 1 to 3, of no byte, or that ends
    /// past a `u64`.
    Save,
    /// What a call gave (kind 30) of a call other than 2, 6, 8 or 10, of
    /// nothing, or of bytes that are not as many as it gave.
    Gave,
    /// What stood at a file's start (kind 31) of an event other than a tick,
    /// a link up, a call and what one gave.
    Stood,
    /// A hand-off (kind 23) of a form other than 1 to 14, 24 or 25, a form
    /// 10 whose first byte is not 1, 2 or 3, or 3 with group 1, a group
    /// number past 1, or a list of sessions that does not read.
    HandOff,
    /// A line call recorded (kind 24) whose number is not 1 to 9, or a
    /// take's threads that do not rise strictly.
    Call,
    /// A frame received in part (kind 25) whose list is empty, does not
    /// rise strictly, names a place past the frame's messages or names
    /// every one of them, or that holds more or fewer messages than its
    /// list names.
    Part,
}

impl From<Refused> for Bad {
    fn from(r: Refused) -> Self {
        Bad::Field(r)
    }
}

impl From<crate::file::Bad> for Bad {
    fn from(b: crate::file::Bad) -> Self {
        use crate::file::Bad as F;
        match b {
            F::Field(r) => Bad::Field(r),
            F::Magic => Bad::Magic,
            F::FileKind => Bad::FileKind,
            F::Version => Bad::Version,
            F::Reserved => Bad::Reserved,
            F::HeaderCrc => Bad::HeaderCrc,
        }
    }
}

impl<'a> Reader<'a> {
    /// A tape's header, checked whole: magic, file kind, version, the
    /// reserved byte and the checksum.
    ///
    /// # Errors
    /// The [`Bad`] that names the first field that is wrong.
    pub fn tape_header(&mut self) -> Result<Header, Bad> {
        self.file_header(FILE_KIND, VERSION).map_err(Bad::from)
    }

    /// One event, read strictly: its kind, its length, then its body with
    /// nothing after its fields.
    ///
    /// # Errors
    /// The [`Bad`] that names what was wrong; [`Bad::Field`] of
    /// [`Refused::PastEnd`] when the bytes end inside the event.
    pub fn tape_event(&mut self) -> Result<Event<'a>, Bad> {
        self.tape_event_in(&mut Keys::new())
    }

    /// As [`Reader::tape_event`], with a room for an open's options to keep
    /// a wide object's keys in ([`Keys`]), so a reader of many events makes
    /// no heap call for them once the room is warm.
    ///
    /// # Errors
    /// As [`Reader::tape_event`].
    pub fn tape_event_in(&mut self, keys: &mut Keys) -> Result<Event<'a>, Bad> {
        let mut r = *self;
        let k = r.u8()?;
        if k == 0 || k > kind::LAST || k == kind::RETIRED {
            return Err(Bad::Kind);
        }
        let len = r.varint()?;
        let mut b = Reader::new(r.take(len)?);
        let e = body(k, &mut b, keys)?;
        if !b.is_done() {
            return Err(Bad::Trailing);
        }
        *self = r;
        Ok(e)
    }

    /// What stood as a tape file began, read strictly.
    fn tape_stood(&mut self) -> Result<Stood<'a>, Bad> {
        let mut r = *self;
        let _kind = r.u8()?;
        let len = r.varint()?;
        let mut b = Reader::new(r.take(len)?);
        let (trips, events) = (b.varint()?, b.rest());
        while !b.is_done() {
            let e = b.tape_event()?;
            if !matches!(e, Event::Tick { .. } | Event::LinkUp { .. } | Event::Called { .. } | Event::Gave { .. }) {
                return Err(Bad::Stood);
            }
        }
        *self = r;
        Ok(Stood { trips, events })
    }

    /// Sixteen bytes, such as a member id or a resource id.
    pub(super) fn id16(&mut self) -> Result<[u8; 16], Refused> {
        let mut out = [0u8; 16];
        out.copy_from_slice(self.take(16)?);
        Ok(out)
    }

    fn group(&mut self) -> Result<Group, Refused> {
        Ok(Group { resource: self.id16()?, group: self.u16()? })
    }

    /// A journal pointer; `empty` lets a count of 0 through, with a first
    /// chain number of 0.
    fn pointer(&mut self, empty: bool) -> Result<Pointer, Bad> {
        let first = self.u64()?;
        let count = self.varint()?;
        if count == 0 && !(empty && first == 0) {
            return Err(Bad::EmptyPointer);
        }
        if count > 0 && first.checked_add(count - 1).is_none() {
            return Err(Bad::TooBig);
        }
        Ok(Pointer { first, count })
    }

    /// A byte that is 0 or 1.
    pub(super) fn flag(&mut self) -> Result<bool, Bad> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Bad::Flag),
        }
    }

    /// A row-key list (SHAPES 5.1): a count of steps, at least 1, then the
    /// steps.
    fn row_key(&mut self) -> Result<(), Refused> {
        let mut r = *self;
        if r.varint()? == 0 {
            return Err(Refused::EmptyKey);
        }
        self.steps()?;
        Ok(())
    }

    /// A listen's fields: a count, then each a field path of one step at
    /// least; a count of 0 when nothing listens.
    fn fields(&mut self, on: bool) -> Result<&'a [u8], Bad> {
        let from = *self;
        let count = self.varint()?;
        if count > 0 && !on {
            return Err(Bad::Fields);
        }
        for _ in 0..count {
            let mut r = *self;
            if r.varint()? == 0 {
                return Err(Bad::Fields);
            }
            self.steps()?;
        }
        Ok(self.since(from))
    }

    /// A read's operands, by its form (SHAPES 10.1 call 6).
    fn operands(&mut self, f: u8) -> Result<&'a [u8], Bad> {
        let from = *self;
        match f {
            form::BY_KEY => {
                for _ in 0..self.varint()? {
                    self.row_key()?;
                }
            }
            form::BY_NUMBER => {
                for _ in 0..self.varint()? {
                    self.varint()?;
                }
            }
            form::PASS => {
                self.varint()?;
                if self.flag()? {
                    self.row_key()?;
                }
            }
            form::COUNT => {}
            form::MARKS => {
                if self.u64()? >> 51 != 0 {
                    return Err(Bad::TooBig);
                }
            }
            _ => return Err(Bad::Form),
        }
        Ok(self.since(from))
    }
}

/// The line call a kind 24 event records, read again as the event of its
/// own kind ([`call_kind`]): the input it carried, read strictly.
///
/// # Errors
/// As the reader refuses that kind's body.
pub fn called<'a>(call: u8, input: &'a [u8]) -> Result<Event<'a>, Bad> {
    let k = call_kind(call).ok_or(Bad::Call)?;
    let mut b = Reader::new(input);
    let e = body(k, &mut b, &mut Keys::new())?;
    if !b.is_done() {
        return Err(Bad::Trailing);
    }
    Ok(e)
}

/// An event's body of kind `k`, from `b`, which holds the body and nothing
/// else. A loop over a count reads one item a turn, each two bytes or more
/// but a row number's one, so a count past the bytes left ends in a
/// refusal, never in a long loop.
fn body<'a>(k: u8, b: &mut Reader<'a>, keys: &mut Keys) -> Result<Event<'a>, Bad> {
    Ok(match k {
        kind::FRAME => {
            let link = b.u32()?;
            if link & POINTED != 0 {
                return pointed(link & !POINTED, b);
            }
            let frame = b.take(b.left())?;
            if whole_len(frame) != Some(len64(frame)) {
                return Err(Bad::NotOneFrame);
            }
            Event::Frame { link, frame }
        }
        kind::POINTER => Event::Pointer(b.pointer(false)?),
        kind::TICK => Event::Tick { steady_ns: b.u64()?, wall_ms: b.u64()? },
        kind::FSYNC => Event::Fsync { durable: b.u64()? },
        kind::FREE => {
            Event::Free { free: b.u64()?, written: b.u64()?, reserve: b.u64()?, threads: b.u32()?, room: b.u64()? }
        }
        kind::STORE => {
            let (resource, form) = (b.varint()?, b.u8()?);
            if !(1..=3).contains(&form) {
                return Err(Bad::Store);
            }
            Event::Store { resource, form, id: b.id16()? }
        }
        kind::BOOT => {
            let (group, first, last) = (b.group()?, b.u64()?, b.u64()?);
            let end = match b.u8()? {
                0 => Ends::More,
                1 => Ends::Last,
                2 => Ends::Now,
                _ => return Err(Bad::Boot),
            };
            // A piece with no row (spec/SHAPES.md 11, "One legal form").
            let none = end != Ends::More && last.checked_add(1) == Some(first);
            if first > last && !none {
                return Err(Bad::Boot);
            }
            Event::Boot { group, first, last, end }
        }
        kind::BAD_BATCH => Event::BadBatch { group: b.group()?, index: b.u64()?, term: b.u64()? },
        kind::HAND_IN => Event::HandIn(b.take(b.left())?),
        kind::LINK_UP => Event::LinkUp { link: b.u32()?, hello: b.take(b.left())? },
        kind::LINK_DOWN => Event::LinkDown { link: b.u32()? },
        kind::TAKE => Event::Take { room: b.varint()? },
        kind::LISTEN => {
            let resource = b.varint()?;
            let on = b.flag()?;
            Event::Listen { resource, on, fields: b.fields(on)? }
        }
        kind::READ => {
            let resource = b.varint()?;
            let room = b.varint()?;
            let form = b.u8()?;
            Event::Read { resource, room, form, operands: b.operands(form)? }
        }
        kind::OPEN => match b.u8()? {
            1 => Event::Open { name: b.text()?, options: b.value(keys)? },
            2 => Event::Close { resource: b.varint()? },
            _ => return Err(Bad::OpenCode),
        },
        kind::DRAIN => Event::Drain { room: b.varint()? },
        kind::HEALTH => Event::Health { room: b.varint()? },
        kind::DIGEST => Event::Digest { inputs: b.u64()?, digest: b.u64()? },
        kind::SUB => {
            let link = b.u32()?;
            let message = b.take(b.left())?;
            let mut m = Reader::new(message);
            if !matches!(loose_message(&mut m), Ok((SUB | END, _))) || !m.is_done() {
                return Err(Bad::NotOneMessage);
            }
            Event::Sub { link, message }
        }
        kind::SENT => Event::Sent { link: b.u32()?, count: b.varint()? },
        kind::LOG => {
            let link = b.u32()?;
            let sub = b.varint()?;
            match b.u8()? {
                log::FROM => Event::LogFrom { link, sub, first: b.varint()?, cut: cut_list(b)? },
                log::PAST => {
                    let index = b.varint()?;
                    let entry = b.pointer(true)?;
                    if entry.count > 1 {
                        return Err(Bad::LogRead);
                    }
                    Event::Past { link, sub, index, entry }
                }
                log::BACK => {
                    if link != 0 || sub != 0 {
                        return Err(Bad::LogRead);
                    }
                    let group = b.group()?;
                    let first = b.varint()?;
                    let count = b.varint()?;
                    if count == 0 {
                        return Err(Bad::LogRead);
                    }
                    first.checked_add(count - 1).ok_or(Bad::TooBig)?;
                    Event::Back { group, first, count, rows: chain_list(b, count)? }
                }
                _ => return Err(Bad::LogRead),
            }
        }
        kind::FRESH => Event::Fresh { resource: b.varint()? },
        kind::STEP => {
            let (resource, group, room) = (b.varint()?, b.u16()?, b.varint()?);
            Event::Step { resource, group, room, asks: b.take(b.left())? }
        }
        kind::HAND => Event::Hand(hand_body(b, keys)?),
        kind::CALL => {
            let call = b.u8()?;
            let k = call_kind(call).ok_or(Bad::Call)?;
            if k == kind::TAKE {
                let start = *b;
                b.varint()?;
                let input = b.since(start);
                Event::Called { call, input, threads: rising_list(b, 0, None, Bad::Call)? }
            } else {
                let input = b.take(b.left())?;
                let mut i = Reader::new(input);
                body(k, &mut i, keys)?;
                if !i.is_done() {
                    return Err(Bad::Trailing);
                }
                Event::Called { call, input, threads: &[] }
            }
        }
        kind::PART => {
            let link = b.u32()?;
            let list = rising_list(b, 1, None, Bad::Part)?;
            let of = b.varint()?;
            if link & POINTED != 0 {
                let (count, rows, part) = pointed_parts(b)?;
                fits(list, of, part, true)?;
                return Ok(Event::PartPointed { link: link & !POINTED, list, of, count, rows, part });
            }
            let part = b.take(b.left())?;
            fits(list, of, part, false)?;
            Event::Part { link, list, of, part }
        }
        kind::HELD => Event::Held,
        kind::SAVE => return save(b),
        kind::GAVE => return super::gave::read(b),
        _ => return Err(Bad::Kind),
    })
}

/// A tape read whole and strictly by [`read`]: its header, its events'
/// bytes, and how many bytes of a torn last event were cut.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Read<'a> {
    /// The header.
    pub header: Header,
    /// What stood as the file began; none in a life's first.
    pub stood: Option<Stood<'a>>,
    /// Every whole event, each already read strictly.
    pub events: &'a [u8],
    /// How many bytes at the end were a torn last event, and cut.
    pub torn: u64,
}

/// What stood as a tape file began (kind 31), so that the file reads alone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stood<'a> {
    /// The main thread's takes and hand-ins so far.
    pub trips: u64,
    /// The events from before the file that still hold, whole: the last tick
    /// and the links up; then opens, a take of their items, and the last
    /// call while what it gave may come, as kinds 24 and 30 have them.
    pub events: &'a [u8],
}

/// Where a tape was refused, and why.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refusal {
    /// The byte offset in the file where the header, or the event, that is
    /// wrong starts.
    pub at: u64,
    /// What was wrong.
    pub why: Bad,
}

/// Reads a tape file whole and strictly: the header, what stood as it
/// began, then every event. A torn last event is cut and counted ([`Read::torn`]); any other wrong
/// byte refuses the tape, saying where.
///
/// # Errors
/// A [`Refusal`]: the offset of the header or event that is wrong, and why.
pub fn read<'a>(bytes: &'a [u8]) -> Result<Read<'a>, Refusal> {
    let mut r = Reader::new(bytes);
    let header = r.tape_header().map_err(|why| Refusal { at: 0, why })?;
    let whole = |r: Reader<'a>, why| {
        let torn = why == Bad::Field(Refused::PastEnd) && torn_here(r);
        if torn {
            Ok(r.left())
        } else {
            Err(Refusal { at: len64(bytes) - r.left(), why })
        }
    };
    let (mut stood, mut torn) = (None, 0);
    if r.rest().first() == Some(&kind::STOOD) {
        match r.tape_stood() {
            Ok(s) => stood = Some(s),
            Err(why) => torn = whole(r, why)?,
        }
    }
    let start = r;
    while torn == 0 && !r.is_done() {
        if let Err(why) = r.tape_event() {
            torn = whole(r, why)?;
        }
    }
    Ok(Read { header, stood, events: r.since(start), torn })
}

/// Whether an event whose read ran past the end of its bytes is torn: the
/// file ends inside its length or its body. The event's read already took
/// its kind (one SHAPES gives) and refused a length past its shortest form,
/// so only this is left to ask. A body that is all there but ends inside
/// one of its fields is no torn event: it is whole and wrong.
fn torn_here(mut r: Reader<'_>) -> bool {
    let _kind = r.u8();
    r.varint().map_or(true, |len| r.left() < len)
}

impl<'a> Read<'a> {
    /// The events, in order. They were read strictly by [`read`], so this
    /// walks them by their lengths.
    #[must_use]
    pub const fn iter(&self) -> Events<'a> {
        Events(Reader::new(self.events))
    }
}

/// The events of a [`Read`], in order.
#[derive(Clone, Copy, Debug)]
pub struct Events<'a>(Reader<'a>);

impl<'a> Iterator for Events<'a> {
    type Item = Event<'a>;

    fn next(&mut self) -> Option<Event<'a>> {
        self.0.tape_event().ok()
    }
}

/// Kind 29: a step of a save, a run of one loaded, or one named.
fn save<'a>(b: &mut Reader<'a>) -> Result<Event<'a>, Bad> {
    let (form, group) = (b.u8()?, b.group()?);
    if form == 1 {
        return Ok(Event::Save { group, begins: b.flag()? });
    }
    if form == 3 {
        return Ok(Event::Saved { group, index: b.u64()?, term: b.u64()? });
    }
    let file = (b.u64()?, b.u64()?, b.u64()?);
    let (part, at, len) = (b.u8()?, b.u64()?, b.varint()?);
    if form != 2 || !(1..=3).contains(&part) || len == 0 || at.checked_add(len).is_none() {
        return Err(Bad::Save);
    }
    Ok(Event::Load { group, file, part, at, len })
}
