//! The open batch, the record writer and the seal (DESIGN 2.2, 2.4; SHAPES
//! 5.2, 5.3).
//!
//! The judge writes each record it takes into the open batch once, with
//! `wire`'s writers, its change copied from the ask's bytes once (CP2).
//! With the `tally` feature, the open batch counts its records, their bytes
//! and the bytes of changes it copied, at the calls that write them, and
//! the kernel's tests read that no other file the take runs through copies
//! bytes (`tests/rules.rs`).
//! The batch opens with its first record: room for the head first, which
//! the seal fills. Each record's writer gives where the record's field
//! path and value sit in the batch, which the tail row keeps, so the apply
//! from tail rows reads them with no parse (`row-store.2`).
//!
//! A record takes its slot's next sequence from the log end
//! (`slot-sequence.1`) and carries the writer's stream, number and floor
//! (`stream-numbers.5`).
//!
//! **The seal** fills the head: the resource and group, the term this copy
//! leads in, the base offset at the log end, the writer time, never back
//! (`writer-time.3`), and the count. Then it appends the checksum over it
//! all, one pass (`batch-checksum.1`), and swaps the sealed bytes into
//! [`Effects::batch`]. The open batch takes the buffer the caller left
//! there, which keeps its room: the caller hands the sealed batch on by
//! swap, and its free list is the buffer it gives back.
//!
//! **The cap** (`links.4`'s batch half; spec/SHELL.md 2.6). A sealed batch
//! is at most 2^20 bytes, its head and its checksum counted. Before the
//! door judges an item, it reckons the most bytes the item can add
//! ([`RECORD_MOST`] and the bytes it copies) and asks [`Group::fit`]: it
//! fits what is left; or the open batch holds records, and the caller
//! seals it and steps the item again ([`Effects::full`]), or, while the
//! batch before waits for its place, the item is refused `retry`; or it
//! could never fit, and is refused `too-large`.
use alloc::vec::Vec;
use rule::rule;
use wire::batch::{begin, fill_head, Head, CRC_LEN, EMPTY};
use wire::change::{Change, Steps};
use wire::crc::crc32;
use wire::num::{ix, len32, len64, put_u32};
use wire::record::{
    key_bytes, put_change_record, put_change_record_ending, put_change_record_more, put_expiry_record, put_mark_record,
    put_outcome_record, put_outcome_record_locked, put_set_record, put_set_record_ending, put_set_record_more, Ending,
    Lock, More, Numbers, Outcome, Reason, HEAD_MOST,
};

use crate::chunks::Chunks;
use crate::effect::Effects;
use crate::group::Group;
use crate::seq::Seq;
use crate::tail::Bytes;

/// A sealed batch's cap: 2^20 bytes, its head and its checksum counted
/// (`links.4`; SHAPES 1's 1 MB, read as MiB, and 5.3 field 1).
pub(crate) const CAP: u64 = 1 << 20;

/// The most bytes a record adds to a batch past the bytes it copies: its
/// fields before its body at their widest, and 3 for an outcome's own
/// bytes past its row steps. So the largest change a batch takes is
/// 2^20 - 55 - 52 bytes.
pub(crate) const RECORD_MOST: u64 = HEAD_MOST + 3;

/// The most bytes an empty batch takes in: the cap, less its head and its
/// checksum.
pub(crate) const ROOM_MOST: u64 = CAP - EMPTY as u64;

/// What the door does with an item, by the most bytes it can add to the
/// open batch ([`Group::fit`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fit {
    /// It fits what is left: judged as before.
    Fits,
    /// It does not, the open batch holds records, and the batch before
    /// has its place: the door takes nothing of it and says so
    /// ([`Effects::full`]), and the caller seals and steps it again.
    Full,
    /// It does not, the open batch holds records, and the batch before
    /// waits for its place, which only a caller that steps the group's
    /// `Appended` later gives (Node places a batch in the step that
    /// seals it): an ask or a call is refused `retry`, and a step's
    /// question is asked again after the seal.
    Wait,
    /// It could never fit: the open batch is empty, and the item is more
    /// than any batch takes in. Refused `too-large`.
    Never,
}

/// What one record holds.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Put<'a> {
    /// A data change, copied whole from the ask.
    Change(&'a Change<'a>),
    /// An op's record (`judged-writes.2`; spec/SURFACE.md 5.6, pick
    /// 7): an update of the change's key, its row key and field path
    /// copied from the ask, that sets the result the judge made.
    Set(&'a Change<'a>, &'a [u8]),
    /// An outcome with no change, on the row of these steps.
    Outcome(&'a Steps<'a>, Outcome),
    /// A deriver's bare mark: no change and no key, its output slot alone
    /// (record kind 2; the deriver's design, 2.9).
    Mark(u16),
    /// A whole-row set copied whole from the ask, with the row's end and
    /// its length, fields 12 and 15, after it (`writer-time.4`): a set
    /// with a ttl.
    Ending(&'a Change<'a>, Ending),
    /// [`Put::Set`] with the row's end and its length after it: a
    /// whole-row op with a ttl, or a touch, which sets the row's value at
    /// the log end.
    SetEnding(&'a Change<'a>, &'a [u8], Ending),
    /// An expiry (record kind 3, `writer-time.5`): the remove of the whole
    /// row whose row key's list these bytes are, and its reason.
    Expiry(&'a [u8], Reason),
}

/// The open batch: its bytes, the head's room first, and how many records
/// it holds.
#[derive(Debug, Default)]
pub(crate) struct Open {
    pub(crate) bytes: Vec<u8>,
    pub(crate) count: u32,
    /// Its thread's level of free space (spec/HEAL.md 2.11; `full.rs`):
    /// the one byte the write path reads for a full disk.
    pub(crate) level: crate::full::Level,
    /// Whether it holds the home group's first entry (HEAL 2.3).
    pub(crate) system: bool,
    /// The steps that looked and have not ended (`step.rs`, "The watch").
    /// It sits here since every record joins the log end here.
    pub(crate) watch: Vec<Watch>,
    /// What it wrote, when the tally is built (CP2).
    #[cfg(feature = "tally")]
    pub(crate) wrote: Wrote,
}

/// A step that looked (`step.rs`): its call, and the slot it may have read.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Watch {
    pub(crate) link: u32,
    pub(crate) ask: u64,
    pub(crate) slot: u16,
    /// The sequence of the first record with a change that joined the
    /// slot's log end since its try's first look, 0 for none; or
    /// [`Watch::DROPPED`].
    pub(crate) moved: u64,
}

impl Watch {
    /// A dropped batch took records back. It is below every sequence a
    /// step's undo goes back to, which is its call's take record's or more.
    pub(crate) const DROPPED: u64 = 1;
}

/// What the open batch wrote, counted as it writes (CP2).
#[cfg(feature = "tally")]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Wrote {
    /// Records.
    pub(crate) records: u64,
    /// Their bytes.
    pub(crate) bytes: u64,
    /// Bytes of changes copied from asks.
    pub(crate) changes: u64,
}

/// What writing one record gave: the sequence it took, and where its field
/// path and value sit in the batch (none for an outcome or a bare mark).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Written {
    pub(crate) seq: u64,
    pub(crate) path: Bytes,
    pub(crate) value: Bytes,
}

/// Where the open batch stood before a batch's first item
/// (`writer-judging.6`; `whole.rs`): a refused item puts it back there.
#[derive(Clone, Copy, Debug)]
pub(crate) struct OpenMark {
    len: u32,
    count: u32,
    #[cfg(feature = "tally")]
    wrote: Wrote,
}

impl OpenMark {
    /// How many records it held.
    pub(crate) fn count(self) -> u32 {
        self.count
    }
}

impl Open {
    /// Where the open batch stands, for [`Open::undo`].
    pub(crate) fn mark(&self) -> OpenMark {
        OpenMark {
            len: len32(&self.bytes).expect("kernel: the open batch is below 4 GiB"),
            count: self.count,
            #[cfg(feature = "tally")]
            wrote: self.wrote,
        }
    }

    /// Puts the open batch back where `m` was taken: the records written
    /// since leave it.
    pub(crate) fn undo(&mut self, m: OpenMark) {
        self.bytes.truncate(ix(m.len));
        self.count = m.count;
        #[cfg(feature = "tally")]
        {
            self.wrote = m.wrote;
        }
    }

    /// Writes one record of `slot` into the open batch, with the writer's
    /// numbers `n`. Gives the sequence it took and where its field path and
    /// value sit.
    pub(crate) fn put(&mut self, seq: &mut Seq, slot: u16, n: &Numbers, body: Put<'_>) -> Written {
        let (s, n, from) = self.next(seq, slot, n);
        // The one copy of a change: `wire`'s writer appends its bytes whole.
        let (change, path, value) = match body {
            Put::Change(c) => {
                put_change_record(&mut self.bytes, s, &n, c);
                self.change_spans(c, 0)
            }
            Put::Set(c, value) => {
                put_set_record(&mut self.bytes, s, &n, c, value);
                self.set_spans(c, value, 0)
            }
            Put::Outcome(row, o) => {
                put_outcome_record(&mut self.bytes, s, &n, row, o);
                (0, Bytes::default(), Bytes::default())
            }
            Put::Mark(to) => {
                put_mark_record(&mut self.bytes, s, &n, to);
                (0, Bytes::default(), Bytes::default())
            }
            Put::Ending(c, ends) => {
                put_change_record_ending(&mut self.bytes, s, &n, c, ends);
                self.change_spans(c, ends.size())
            }
            Put::SetEnding(c, value, ends) => {
                put_set_record_ending(&mut self.bytes, s, &n, c, value, ends);
                self.set_spans(c, value, ends.size())
            }
            Put::Expiry(row, why) => {
                put_expiry_record(&mut self.bytes, s, &n, row, why);
                // The row key, its field path of no steps (one byte), then
                // the reason's byte.
                (0, Bytes { at: self.end() - 2, len: 1 }, Bytes::default())
            }
        };
        self.wrote(slot, from, change, Written { seq: s, path, value })
    }

    /// The record that starts at `from` is written: `w`, `change` bytes of
    /// it copied from an ask's change. One with a change marks each step
    /// that watches its slot.
    #[inline(always)]
    #[allow(clippy::inline_always)]
    fn wrote(&mut self, slot: u16, from: u64, change: u64, w: Written) -> Written {
        self.count += 1;
        self.count_wrote(len64(&self.bytes) - from, change);
        if !self.watch.is_empty() && w.path.len != 0 {
            self.joined(slot, w.seq);
        }
        w
    }

    /// A record with a change took `seq` in `slot`.
    #[cold]
    fn joined(&mut self, slot: u16, seq: u64) {
        for w in self.watch.iter_mut().filter(|w| w.slot == slot && w.moved == 0) {
            w.moved = seq;
        }
    }

    /// [`Open::put`] of a write's first record under `lock`, or that ties
    /// its row to its stream (`tie`; spec/SURFACE.md 5.17): with more-flags
    /// bit 2 and field 13, after field 12 when it has an end, and with bit
    /// 1, which has no field (SHAPES 5.2; spec/SURFACE.md 5.16). A data
    /// change, or a remove of nothing's outcome under a lock, the one
    /// outcome that carries one.
    ///
    /// # Panics
    /// On any other record: the judge's fault.
    #[cold]
    pub(crate) fn put_more(
        &mut self,
        seq: &mut Seq,
        slot: u16,
        n: &Numbers,
        body: Put<'_>,
        (tie, lock): (bool, Option<Lock<'_>>),
    ) -> Written {
        let (s, n, from) = self.next(seq, slot, n);
        let at = |end| More { end, tie, lock };
        let (change, path, value) = match body {
            Put::Change(c) => {
                put_change_record_more(&mut self.bytes, s, &n, c, &at(None));
                self.change_spans(c, len32_of_u64(at(None).len()))
            }
            Put::Set(c, value) => {
                put_set_record_more(&mut self.bytes, s, &n, c, value, &at(None));
                self.set_spans(c, value, len32_of_u64(at(None).len()))
            }
            Put::Ending(c, ends) => {
                put_change_record_more(&mut self.bytes, s, &n, c, &at(Some(ends)));
                self.change_spans(c, len32_of_u64(at(Some(ends)).len()))
            }
            Put::SetEnding(c, value, ends) => {
                put_set_record_more(&mut self.bytes, s, &n, c, value, &at(Some(ends)));
                self.set_spans(c, value, len32_of_u64(at(Some(ends)).len()))
            }
            Put::Outcome(row, Outcome::Nothing) => {
                let Some(lock) = lock.filter(|_| !tie) else {
                    panic!("kernel: a remove of nothing carries a lock, and no tie (SHAPES 5.2)")
                };
                put_outcome_record_locked(&mut self.bytes, s, &n, row, lock);
                (0, Bytes::default(), Bytes::default())
            }
            Put::Outcome(..) | Put::Mark(_) | Put::Expiry(..) => {
                panic!("kernel: only a data change and a remove of nothing carry a lock, and only a change a tie (SHAPES 5.2)")
            }
        };
        self.wrote(slot, from, change, Written { seq: s, path, value })
    }

    /// What every record takes before its bytes: the batch opened with its
    /// first, the slot's next sequence and the writer's numbers as the
    /// record carries them. Gives those and where the record starts.
    #[inline(always)]
    #[allow(clippy::inline_always)]
    fn next(&mut self, seq: &mut Seq, slot: u16, n: &Numbers) -> (u64, Numbers, u64) {
        if self.count == 0 {
            begin(&mut self.bytes);
        }
        // The slot's next sequence, from the log end. Off, from the
        // applied one.
        let last = rule!("slot-sequence.1", seq.end(slot), off = seq.applied_all()[ix(u32::from(slot))]);
        let s = last + 1;
        seq.set_end(slot, s);
        // The record carries the writer's number, so the mark moves with
        // it on every copy. Off, the number is written as 0.
        let number = rule!("stream-numbers.5", n.number, off = 0);
        (s, Numbers { stream: n.stream, number, floor: n.floor }, len64(&self.bytes))
    }

    /// The bytes of a change record just written, `after` bytes of more
    /// fields past its change: the change's length, and where its field
    /// path and value sit. The change's bytes end the record but for those:
    /// its row key, its field path, then its value, so each sits at a
    /// length from the end.
    #[inline(always)]
    #[allow(clippy::inline_always)]
    fn change_spans(&self, c: &Change<'_>, after: u32) -> (u64, Bytes, Bytes) {
        let end = self.end() - after;
        let start = end - len32_of(c.bytes());
        let at = start + len32_of(c.rows().bytes());
        let path = Bytes { at, len: len32_of(c.path().bytes()) };
        let value = c.value().map_or(Bytes::default(), |v| Bytes { at: end - len32_of(v), len: len32_of(v) });
        (len64(c.bytes()), path, value)
    }

    /// The same of a set record of `value` on `c`'s key: the key, then the
    /// value, end it but for `after` bytes.
    #[inline(always)]
    #[allow(clippy::inline_always)]
    fn set_spans(&self, c: &Change<'_>, value: &[u8], after: u32) -> (u64, Bytes, Bytes) {
        let end = self.end() - after;
        let at = end - len32_of(value);
        let path_len = len32_of(c.path().bytes());
        let path = Bytes { at: at - path_len, len: path_len };
        (len64(key_bytes(c)), path, Bytes { at, len: len32_of(value) })
    }

    /// The open batch's length.
    fn end(&self) -> u32 {
        len32_of(&self.bytes)
    }

    /// Counts a record of `bytes` bytes written, `change` of them copied
    /// from an ask's change, when the tally is built.
    #[cfg(feature = "tally")]
    fn count_wrote(&mut self, bytes: u64, change: u64) {
        self.wrote.records += 1;
        self.wrote.bytes += bytes;
        self.wrote.changes += change;
    }

    #[cfg(not(feature = "tally"))]
    #[inline]
    fn count_wrote(&mut self, _: u64, _: u64) {}
}

/// A length in a batch, which is below 4 GiB (SHAPES 5.3 field 1).
fn len32_of(b: &[u8]) -> u32 {
    len32(b).expect("kernel: a batch is below 4 GiB")
}

/// The same, of a count of bytes.
fn len32_of_u64(n: u64) -> u32 {
    u32::try_from(n).expect("kernel: a batch is below 4 GiB")
}

impl Group {
    /// The bytes the open batch would seal to as it stands.
    pub(crate) fn used(&self) -> u64 {
        if self.open.count == 0 {
            u64::from(EMPTY)
        } else {
            len64(&self.open.bytes) + u64::from(CRC_LEN)
        }
    }

    /// What the door does with an item that can add `most` bytes to the
    /// open batch (`links.4`'s batch half; spec/SHELL.md 2.6): it fits
    /// what is left of the cap, or the open batch holds records and must
    /// be sealed first ([`Fit::Full`], or [`Fit::Wait`] while the batch
    /// before waits for its place), or the item could never fit
    /// ([`Fit::Never`]).
    pub(crate) fn fit(&self, most: u64) -> Fit {
        // The bound against what is left. Off, every item fits, so a batch
        // may pass the cap, as before the cut.
        if rule!("links.4", self.used().saturating_add(most) <= CAP, off = true) {
            Fit::Fits
        } else if self.open.count == 0 {
            Fit::Never
        } else if self.tail.unplaced() {
            Fit::Wait
        } else {
            Fit::Full
        }
    }

    /// The time a batch sealed at `clock` is stamped with. It sets W to it
    /// too, on a copy that leads and whose batch before has its place; W
    /// never goes back in a term. Node calls it before each step it hands
    /// the group to judge (`Node::step_judged`), since a quiet group's last
    /// seal may be an hour old, and a ttl counted from it would be past
    /// before its write (spec/SURFACE.md 5.13 pick 1).
    pub(crate) fn clocked(&mut self, clock: u64) -> u64 {
        // Writer time never goes back: the larger of the clock and the
        // last time at the log end. Off, the clock as given.
        let time = rule!("writer-time.3", clock.max(self.time.end), off = clock);
        if self.term.is_some() && !self.tail.unplaced() {
            let w = &mut self.expiry.hook.now;
            *w = Some(w.map_or(time, |w| w.max(time)));
        }
        time
    }

    /// E5: seals the open batch, if it holds records, into `fx.batch`, with
    /// writer time from `clock`. On a copy that leads, whose batch before
    /// has its place, first the time is stamped as now, W (`expiry.rs`),
    /// and each row whose end is below it goes, while its expiry fits
    /// (`writer-time.4`, `.5`), the seal of an empty batch included. W
    /// never goes back in a term: an empty seal stamps no batch, so the
    /// log's last time may stay below the W it set, and a clock that went
    /// back since stamps the next batch below that W.
    ///
    /// # Panics
    /// On a copy that leads in no term, since the batch's head names one:
    /// [`crate::Input::Gained`] gives it. And while the batch sealed before
    /// waits for its place in the log.
    pub(crate) fn seal(&mut self, c: &mut Chunks, clock: u64, fx: &mut Effects) {
        let time = self.clocked(clock);
        if self.term.is_some() && !self.tail.unplaced() && self.expiry.due(time).is_some() {
            self.expire(c, time);
        }
        // Then a lapsed session's tied rows (`presence-rows.6`; `ties.rs`):
        // queued only on the leader's copy.
        if self.ties.waiting() && !self.tail.unplaced() {
            self.remove_tied(c);
        }
        let count = self.open.count;
        if count == 0 {
            return;
        }
        let Some(term) = self.term else {
            panic!("kernel: a seal on a copy that leads in no term; Input::Gained gives the term first")
        };
        // Each batch takes its place in the log before the next is sealed,
        // so `Appended` names the newest.
        assert!(
            !self.tail.unplaced(),
            "kernel: a seal while the batch sealed before it waits for its place in the log; Input::Appended \
             comes first"
        );
        touch!(self.tally, time, 8);
        self.time.end = time;
        let head = Head { resource: self.opts.resource, group: self.opts.group, term, base: self.next_end, time };
        if let Err(why) = fill_head(&mut self.open.bytes, &head, count) {
            panic!("kernel: the open batch of {count} records does not seal: {why:?}");
        }
        // One checksum a batch, made where the batch is made. Off, 0, which
        // every receiver's check refuses.
        let crc = rule!("batch-checksum.1", crc32(&self.open.bytes), off = 0);
        put_u32(&mut self.open.bytes, crc);
        core::mem::swap(&mut self.open.bytes, &mut fx.batch);
        self.open.count = 0;
        self.next_end += u64::from(count);
        // The first entry keeps no tail row: it applies from its bytes, as
        // a follower's does, so its system records reach Node.
        let system = self.open.system;
        self.open.system = false;
        self.tail.seal(term, if system { 0 } else { count }, time, !system);
    }

    /// Whether the open batch holds nothing, so system records may go in.
    pub(crate) fn takes_system(&self) -> bool {
        self.open.count == 0
    }

    /// System records: `records`, back to back, `count` of them, into the
    /// open batch, which holds nothing yet, sealed at the step's end as any
    /// batch (spec/HEAL.md 2.3, "The first entry"; 2.5, "What Node does
    /// with the output").
    ///
    /// # Panics
    /// When the open batch holds a record: the caller's fault.
    pub(crate) fn put_system(&mut self, records: &[u8], count: u32) {
        assert!(self.takes_system(), "kernel: system records go in an empty batch (spec/HEAL.md 2.3)");
        begin(&mut self.open.bytes);
        self.open.bytes.extend_from_slice(records);
        self.open.count = count;
        self.open.system = true;
    }
}
