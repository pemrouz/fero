//! A group that keeps no rows (`stream-rows.1`; DESIGN 2.5, "A resource
//! that keeps no rows"; spec/SURFACE.md 5.18): a group of a resource opened
//! with `rows: false`, which API.md calls a stream. Its records are logged
//! and sent on as any group's, and none is folded into a store.
//!
//! - **The flag**, set by Node at the open ([`Group::keep_rows`]), before
//!   the group takes any input. Off, every group keeps rows.
//! - **The judge.** A step of such a group runs its own copy of the
//!   judge's loop, picked by one test a step (`judge.rs`), so a plain
//!   step's loop holds no test; it warms nothing, and each write comes
//!   here. Past the stream's check, what any group leaves out by the form
//!   is left out; then anything but a whole-row set with no guard, op, ttl
//!   or tie is `no-rows`, a final refusal; then the take. A batch is judged
//!   whole as any batch, its items here (`whole.rs`). Nothing reads or
//!   keeps a key: no probe of the key index, no place's log-end facts, no
//!   overlay row, no end, no tie.
//! - **The apply** folds no record. From bytes, one test a batch
//!   (`apply.rs`) sends the batch here. A leader's apply from its tail rows
//!   is any group's: no row the judge kept here has a place or an overlay
//!   row, so its walk folds none. The slots' sequences, the stream table,
//!   the writer time and the ended sessions are applied as any group's, so
//!   a follower's tables and a leader's agree. The fold of the log's tail
//!   at a gain and after a drop reads no key either (`lead.rs`).
//!
//! What is called from here and from the plain path is called out of line
//! here, or always inlined there: a second call moved the plain path's
//! inlining, and a plain write's count with it.

use rule::rule;
use wire::ask::{check_mark, Guard, Write};
use wire::batch::Batch;
use wire::change::Type;
use wire::code::{DONE, NO_ROWS};
use wire::op::Op;
use wire::record::Body;
use wire::value::{part, Part, BYTES};
use wire::Version;

use crate::apply::{kept, note, parts, slot_of_row, system, version};
use crate::batch::Put;
use crate::chunks::Chunks;
use crate::effect::{Effects, Verdict};
use crate::group::Group;
use crate::input::{Ask, Entry, Held};
use crate::judge::{judged, leave_out, left_out, version_of, Seat};
use crate::lapse::ends;
use crate::streams::{Kept, Side};
use crate::tail::{Kind, Spot};
#[cfg(feature = "tally")]
use crate::tally::size;
use crate::whole::Taken;

impl Group {
    /// Tells the group whether it keeps rows: false for each group of a
    /// resource opened with `rows: false`, as Node tells it at the open
    /// (`line.rs`). Off, the group keeps rows as any group does.
    pub fn keep_rows(&mut self, keep: bool) {
        self.keeps_rows = rule!("stream-rows.1", keep, off = true);
    }

    /// A step's `asks` in a group that keeps no rows: [`Group::asks`]'s
    /// loop with no warming, each write judged by [`Group::rowless`].
    #[cold]
    #[inline(never)]
    pub(crate) fn rowless_asks(
        &mut self,
        c: &mut Chunks,
        asks: &[Ask<'_>],
        own: bool,
        held: &dyn Held,
        fx: &mut Effects,
    ) {
        self.judge_asks::<true>(c, asks, own, held, fx);
    }

    /// An ask whose item is the write `w`, in a group that keeps no rows,
    /// past the door's cap: a batch, judged whole with its items here; a
    /// room write, left out as [`Group::room_write`] leaves one out, else
    /// `no-rows`; any other, past its stream's check, by
    /// [`Group::publish`]. `never`: no batch takes it in. Nothing taken
    /// here holds more than the door reckoned, so the step never stops here.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn rowless(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'_>,
        w: &Write<'_>,
        own: bool,
        never: bool,
        held: &dyn Held,
        fx: &mut Effects,
    ) {
        if ask.parts.count != 1 {
            self.batch::<true>(c, ask, w, own, never, held, fx);
            return;
        }
        let Some(seat) = self.admit(ask, w, own, fx) else { return };
        if w.room {
            let object = matches!(w.change.value().map(part), None | Some(Ok(Part::Object(_))));
            if own || check_mark(ask.parts.stream, w.marked).is_err() || !object {
                leave_out(ask, seat.mark, fx);
            } else {
                self.refuse(ask, w, seat, Spot::None, NO_ROWS, Version::ZERO, fx);
            }
            return;
        }
        self.publish::<false>(ask, w, seat, never, fx);
    }

    /// Judges `w`, an ask's one write or with `B` an item of a batch, in a
    /// group that keeps no rows, past its stream's check, which gave
    /// `seat` (DESIGN 2.5, step 6): what any group leaves out by the form
    /// is left out; anything but a whole-row set with no guard, op, ttl or
    /// tie is `no-rows`, a final refusal, logged as any is (`refuse`);
    /// one more than any batch takes in (`never`) is `too-large`. The take
    /// puts the record a plain group would put and keeps its answer, named
    /// by the record's version, and sets no log-end fact of its key. With
    /// `B`, the refusal and the note wait for the batch's end (`whole.rs`).
    pub(crate) fn publish<const B: bool>(
        &mut self,
        ask: &Ask<'_>,
        w: &Write<'_>,
        seat: Seat,
        never: bool,
        fx: &mut Effects,
    ) {
        let p = &ask.parts;
        if left_out(p, w) || (B && w.op == Some(Op::Merge)) {
            self.out::<B>(ask, seat.mark, fx);
            return;
        }
        let ch = w.change;
        let set = ch.ty() == Type::Update && ch.path().left() == 0;
        if !set || w.op.is_some() || !matches!(w.guard, Guard::None) || w.ttl != 0 || w.tie {
            self.refuse(ask, w, seat, Spot::None, NO_ROWS, Version::ZERO, fx);
            return;
        }
        if never {
            self.too_large(ask, w, seat, Spot::None, fx);
            return;
        }
        let numbers = ask.numbers();
        let written = self.open.put(&mut self.seq, seat.slot, &numbers, Put::Change(&ch));
        let v = version_of(written.seq);
        let kept = Kept::new(p.number, DONE, false, Some(v), None, self.tail.open_mark());
        if B {
            self.whole.notes.push((seat.sid, p.floor, kept));
            self.whole.taken.push(Taken { version: v, made: None, verdict: Verdict::Taken(v), stamped: Some(v) });
        } else {
            self.streams.note(seat.sid, Side::End, p.floor, kept, true);
        }
        let kind = Kind::set(ch.holds(BYTES), false, false, false);
        self.keep(ask, seat, kind, Spot::None, written, v, None, fx);
        if !B {
            judged(fx, Verdict::Taken(v), Some(v), p.number);
        }
    }

    /// The apply from bytes of `batch`, entry `e`'s, read and its head
    /// checked, in a group that keeps no rows: each record's slot
    /// sequence, a session's end and its note in its stream, as the walk
    /// of [`Group::apply`] from bytes makes them; no change is folded. No
    /// record carries a lock, a ttl or a tie: the judge takes none here.
    ///
    /// # Panics
    /// On a bare mark to a slot past the group's count or `wire`'s 4,096,
    /// which no judge of this group takes.
    #[cold]
    #[inline(never)]
    pub(crate) fn rowless_bytes(&mut self, e: Entry<'_>, batch: &Batch<'_>, fx: &mut Effects) {
        let Group { opts, next, seq, streams, lapses, .. } = self;
        let mask = opts.mask();
        for rec in batch.records() {
            let (slot, numbers) = match (rec.body, parts(&rec.body)) {
                (Body::Mark { numbers, slot }, _) => {
                    assert!(
                        u32::from(slot) < opts.bare_slots(),
                        "srchi-marks.12: entry {}'s bare mark names slot {slot}, past this group's {}",
                        e.index,
                        opts.bare_slots()
                    );
                    (slot, numbers)
                }
                (_, Some((row, numbers, _))) => (slot_of_row(&row, mask), numbers),
                (_, None) => {
                    system(&rec, fx);
                    continue;
                }
            };
            seq.apply(slot, rec.seq);
            let sid = streams.find(slot, numbers.stream);
            touch!(self.tally, seqs, 8);
            touch!(self.tally, streams, 8 + size::<Kept>());
            if let Some(session) = ends(&rec.body) {
                lapses.ended_applied(session);
                continue;
            }
            note(
                streams,
                sid,
                numbers.floor,
                kept(&rec.body, numbers.number, version(e.index, rec.seq), Version::ZERO, e.index),
            );
        }
        *next += u64::from(batch.count());
    }
}
