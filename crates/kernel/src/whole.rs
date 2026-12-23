//! A batch judged whole (`writer-judging.6`; spec/SURFACE.md 5.8 picks 3
//! to 8): a client's ask of two writes or more, and a hand-in taken whole
//! (SHAPES 10.2 field 3's bit 7). Its items are judged in order by the one
//! judge, each put in the open batch as it is taken, so each reads the log
//! end with the items before it. While a batch is judged ([`Whole::on`]),
//! nothing of an item leaves the group: a refusal is kept, not sent; the
//! stream notes wait; and each log-end fact an item changes is written
//! down first. When an item is refused, or left out, everything the items
//! before it did is put back ([`Undo`]): their records leave the open
//! batch, the slot's sequence goes back, each place's and overlay key's
//! log-end facts go back, keys put in the overlay and the key index leave
//! them, and their tail rows go. Then the batch is answered by that
//! item's refusal. Taken, its notes are made and its answers wait for the
//! commit, as one write's do.
//!
//! Every item of a batch is in one partition, so in one slot: the slot's
//! sequence is the only one a batch moves.

use alloc::vec::Vec;

use wire::num::put_varint;
use wire::text::put_bytes;
use wire::value::{ARRAY, BYTES};
use wire::version::put_position;
use wire::Version;

use crate::batch::OpenMark;
use crate::effect::Verdict;
use crate::streams::Kept;
use crate::tail::{Made, Mark, Spot};

/// Why an item of a batch was not taken, kept until the batch is put back.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Fail {
    /// A final refusal by `code`. The row's version a `conflict` names,
    /// and where its key sits, are read again once the batch is put back.
    Refused { code: u8 },
    /// Left out: the whole ask is left out.
    LeftOut,
    /// Refused `retry` at once: an item with a ttl, or an `expired` guard
    /// on a row with an end, before the term's first seal (spec/SURFACE.md
    /// 5.13 pick 1).
    Retry,
}

/// One log-end fact an item of a batch changed, as it was before.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Fact {
    /// A place's version and presence at the log end, and whether a record
    /// past its applied version may hold bytes.
    Place { row: u32, end: Version, here: bool, bytes: bool },
    /// The same of a key in the overlay.
    Overlay { id: u32, end: Version, here: bool, bytes: bool },
    /// A key the item put in the overlay and the key index, by its hash.
    Put { id: u32, hash: u32 },
    /// A row's end at the log end, 0 for none (`writer-time.4`; since
    /// slice 4's A3): a place's or a key in the overlay's.
    Ending { spot: Spot, end: u64 },
}

/// What one taken item gives its answer, its version and its op's result,
/// and its judgement once the batch is taken: the verdict and the version
/// its record was stamped with, if it has one.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Taken {
    pub(crate) version: Version,
    pub(crate) made: Option<Made>,
    pub(crate) verdict: Verdict,
    pub(crate) stamped: Option<Version>,
}

/// The state of the batch being judged, kept in the group from batch to
/// batch so its room is made once.
#[derive(Debug, Default)]
pub(crate) struct Whole {
    /// A batch is being judged: an item's refusal is kept, not sent.
    pub(crate) on: bool,
    /// Its items' tail rows take no answer of their own: a client's batch,
    /// answered once. A hand-in's changes are each answered.
    pub(crate) quiet: bool,
    /// The first item not taken, and why.
    pub(crate) fail: Option<Fail>,
    /// The log-end facts the items changed, as they were, in order.
    pub(crate) facts: Vec<Fact>,
    /// The stream notes the items made, each its stream's place, its floor
    /// and its kept answer, made once the batch is taken.
    pub(crate) notes: Vec<(u32, u64, Kept)>,
    /// What each item taken gives its answer, in order.
    pub(crate) taken: Vec<Taken>,
    /// Room for a client batch's answer list.
    pub(crate) list: Vec<u8>,
    /// Room for one item's version as a position.
    at: Vec<u8>,
}

impl Whole {
    /// A batch starts: nothing kept from the one before.
    pub(crate) fn begin(&mut self, quiet: bool) {
        self.on = true;
        self.quiet = quiet;
        self.fail = None;
        self.facts.clear();
        self.notes.clear();
        self.taken.clear();
    }

    /// Keeps `f`, the first item's refusal met; a later one cannot come,
    /// since the batch stops at the first.
    pub(crate) fn refuse(&mut self, f: Fail) {
        if self.fail.is_none() {
            self.fail = Some(f);
        }
    }

    /// The answer list of a client's batch (spec/SURFACE.md 5.8 pick 2;
    /// SHAPES 7.5 `ANSWER` field 10): an array with one entry an item, in
    /// order, each an array of the item's version as bytes, as a position,
    /// and, for an op, its result.
    pub(crate) fn make_list(&mut self) -> &[u8] {
        let Whole { taken, list, at, .. } = self;
        list.clear();
        list.push(ARRAY);
        put_varint(list, wire::num::len64(taken));
        for t in taken.iter() {
            list.push(ARRAY);
            put_varint(list, if t.made.is_some() { 2 } else { 1 });
            at.clear();
            put_position(at, t.version);
            list.push(BYTES);
            put_bytes(list, at);
            if let Some(m) = t.made {
                list.extend_from_slice(m.bytes());
            }
        }
        list
    }
}

/// Where the group stood before a batch's first item: the open batch, the
/// slot's sequence at the log end, and the tail.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Undo {
    pub(crate) open: OpenMark,
    pub(crate) slot: u16,
    pub(crate) seq: u64,
    pub(crate) tail: Mark,
}
