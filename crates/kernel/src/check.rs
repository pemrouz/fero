//! Writes a check of the app's own reads before they are judged
//! (spec/RULES.md 3): the look at them, the test that a look still holds,
//! and the refusal by the check.
//!
//! **A look** ([`Input::Look`]) tries asks of one slot in order at the log
//! end, as a step's question tries its writes (`step.rs`), each in its own
//! stream, so each reads the log end with those before it. It says each
//! row each one changes, as it was and as the write leaves it, and puts
//! everything back. It ends before the first that would change nothing:
//! that one needs no check, and is judged once it is the first.
//!
//! **What is said** is, for each ask looked at ([`Effects::looked`] of
//! them), a pair for each row it changes, then a 0. A pair is the row's
//! key, then the row before and the row after, each a `u8`: [`said::GONE`];
//! [`said::WROTE`] and its value; or, for a row before, [`said::LAST`], the
//! row after in the pair before. A batch is one change, as it lands: a row
//! two of its items change has one pair.
//!
//! **A look holds** while its slot's log end is the one it read
//! ([`Stamp`]). Any record that joins the slot ends it, one that changes no
//! row too: it moves its writer's mark, by which the look judged a number.
//! So does a dropped batch, a lapse fed, and a change of the disk's level.
//!
//! What the look finds and what the judge does after it must be one: a
//! write judged otherwise than it was looked at would leave the next one's
//! check a row that never was. So each test before a write's judge is made
//! here too ([`Group::passes`]), and the judge itself is the same code.
//!
//! [`Input::Look`]: crate::Input::Look

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use wire::ask::{AskParts, Item, Write};
use wire::num::len64;
use wire::op::Op;
use wire::step::said;

use crate::batch::{Fit, RECORD_MOST};
use crate::chunks::Chunks;
use crate::effect::{Effects, Verdict};
use crate::full::{data, Level};
use crate::group::Group;
use crate::input::{Ask, Held};
use crate::judge::{retry, Seat};
use crate::lapse::Lapse;
use crate::reckon::batch_most;
use crate::run_stream::Part;
use crate::streams::OWN;
use crate::whole::{keys, Fail};

/// A look goes no further once the rows it said pass this many bytes, so
/// many small writes to one long row do not make a long answer.
const LOOK_MOST: u64 = 1 << 20;

/// Rows a write changes, each by its key: before it and after, as
/// [`Group::put_whole`] says one, or empty for none.
type Pairs = BTreeMap<Vec<u8>, [Vec<u8>; 2]>;

/// Says each of `pairs` whose row is there before it or after. Gives
/// whether there is one.
fn say(pairs: &Pairs, out: &mut Vec<u8>) -> bool {
    let from = out.len();
    for (key, rows) in pairs {
        if rows.iter().any(|r| r.len() > 1) {
            out.extend_from_slice(key);
            for row in rows {
                out.extend_from_slice(if row.is_empty() { &[said::GONE] } else { row });
            }
        }
    }
    out.len() > from
}

/// What tells a slot's log end, and what the judge reads beside it, from
/// every other it has had in the term.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    /// The slot's last sequence.
    seq: u64,
    /// How often a batch was dropped or a lapse fed ([`Group::shifts`]).
    shifts: u64,
    level: Level,
}

impl Group {
    /// The log end of `slot` as it stands.
    #[must_use]
    pub fn stamp(&self, slot: u16) -> Stamp {
        Stamp { seq: self.seq.end(slot), shifts: self.shifts, level: self.open.level }
    }

    /// Looks at `asks`, writes of one slot. When the first does not fit what
    /// is left of the open batch, which may be sealed, it says so
    /// ([`Effects::full`]) and looks at none.
    pub(crate) fn look_at(&mut self, c: &mut Chunks, asks: &[Ask<'_>], held: &dyn Held, fx: &mut Effects) {
        let Some(Item::Write(first)) = asks.first().map(|a| &a.parts.item) else { return };
        let start = self.undo_mark(first.change.slot(self.opts.mask()));
        self.whole.begin();
        self.whole.within = true;
        let (mut last, used) = (None, self.used());
        for ask in asks {
            let Item::Write(w) = &ask.parts.item else { break };
            let said = fx.said.len();
            let most = batch_most(w);
            let (fit, need) = (self.fit(most), self.used() - used + most);
            let took = fit == Fit::Fits
                && self.passes(ask, w, start.slot).is_some_and(|seat| {
                    if self.keeps_rows {
                        self.pairs::<false>(c, ask, w, seat, &mut last, held, fx)
                    } else {
                        self.pairs::<true>(c, ask, w, seat, &mut last, held, fx)
                    }
                });
            let full = fx.full.take().is_some() || fit == Fit::Full;
            if !took {
                fx.said.truncate(said);
                fx.full = (full && fx.looked == 0 && start.open.count() > 0).then_some(0);
                break;
            }
            fx.said.push(0);
            fx.looked += 1;
            fx.need = fx.need.max(need);
            if len64(&fx.said) > LOOK_MOST {
                break;
            }
        }
        self.whole.within = false;
        self.whole.on = false;
        self.undo_batch(c, start);
    }

    /// Whether `ask`, whose write is `w`, passes each test before its judge,
    /// behind those this look took: the disk's level, the slot, its
    /// stream's lapse, its number, the one before it, and a live call of its
    /// writer. It answers nothing and notes nothing.
    fn passes(&mut self, ask: &Ask<'_>, w: &Write<'_>, slot: u16) -> Option<Seat> {
        let AskParts { stream, number, before, .. } = ask.parts;
        let ((first, count), rows) = (self.opts.held, w.change.rows());
        let short = self.open.level != Level::Room && (data(w) || w.more().any(|m| m.is_ok_and(|m| data(&m))));
        if short || stream == OWN || w.marked || u32::from(slot).wrapping_sub(first) >= count {
            return None;
        }
        let sid = self.streams.find(slot, stream);
        let took = self.whole.notes.iter().rev().find(|n| n.0 == sid);
        let mark = took.map_or_else(|| self.streams.mark(sid), |n| n.2.number);
        let live = !self.calls.none() && Part::of(&rows).is_some_and(|p| self.calls.live(stream, &p));
        let bound = matches!(self.lapses.of(stream), Lapse::No);
        (number > mark && before <= mark && !live && bound).then_some(Seat { slot, sid, mark })
    }

    /// Tries `ask`, whose first write is `w`, and says its pairs. Gives
    /// whether it was taken and changed a row; if not, what it did and said
    /// is the caller's to put back.
    #[allow(clippy::too_many_arguments)]
    fn pairs<'a, const ROWLESS: bool>(
        &mut self,
        c: &mut Chunks,
        ask: &Ask<'a>,
        w: &Write<'a>,
        seat: Seat,
        last: &mut Option<&'a [u8]>,
        held: &dyn Held,
        fx: &mut Effects,
    ) -> bool {
        let (p, first) = (&ask.parts, w.change.rows().next());
        let (mut n, mut any) = (0u64, false);
        // Of a batch, each row an item changes, as it was before them all.
        let (batch, mut was) = (p.count > 1 && !ROWLESS, Pairs::new());
        for m in core::iter::once(Ok(*w)).chain(w.more()) {
            n += 1;
            let Some(one) = m.ok().filter(|m| !m.marked && m.change.rows().next() == first) else { return false };
            let one = Write { next: &[], ..one };
            // Its number has passed, on those looked at before it.
            let a = Ask { reply: ask.reply, parts: AskParts { count: 1, before: 0, item: Item::Write(one), ..*p } };
            if one.room && p.count == 1 && !ROWLESS {
                *last = None;
                return self.room_pairs(c, &a, &one, held, fx);
            }
            let (key, at, from) = (one.change.rows().bytes(), fx.said.len(), self.whole.taken.len());
            let mut row = Vec::new();
            if batch {
                self.put_whole(c, key, held, &mut row);
            } else {
                fx.said.extend_from_slice(key);
                if *last == Some(key) {
                    fx.said.push(said::LAST);
                } else {
                    self.put_whole(c, key, held, &mut fx.said);
                }
            }
            self.item::<ROWLESS>(c, &a, &one, seat, held, fx);
            if fx.full.is_some() || self.whole.fail.is_some() {
                return false;
            }
            // A remove of nothing changes no row, and a touch no value.
            let taken = self.whole.taken[from..].iter().any(|t| matches!(t.verdict, Verdict::Taken(_)));
            if !taken || one.op == Some(Op::Touch) {
                fx.said.truncate(at);
                continue;
            }
            if batch {
                was.entry(key.to_vec()).or_insert([row, Vec::new()]);
                continue;
            }
            match one.change.value() {
                Some(v) if ROWLESS => {
                    fx.said.push(said::WROTE);
                    fx.said.extend_from_slice(v);
                }
                _ => self.put_whole(c, key, held, &mut fx.said),
            }
            (*last, any) = ((!ROWLESS).then_some(key), true);
        }
        if batch {
            *last = None;
            for (key, [_, is]) in &mut was {
                self.put_whole(c, key, held, is);
            }
            any = say(&was, &mut fx.said);
        }
        any && n == p.count
    }

    /// [`Group::pairs`] of a room write: each row there before it or after,
    /// in the order of their keys.
    fn room_pairs(&mut self, c: &mut Chunks, a: &Ask<'_>, w: &Write<'_>, held: &dyn Held, fx: &mut Effects) -> bool {
        let room = &w.change.rows().bytes()[1..];
        let ((mut there, mut buf), mut pairs) = (core::mem::take(&mut self.whole.walked), Pairs::new());
        for side in 0..2 {
            if side == 1 {
                self.room_write(c, a, w, false, held, fx);
            }
            there.clear();
            self.room_held(c, room, (&[], &[]), &mut there, &mut buf);
            for key in keys(&there) {
                self.put_whole(c, key, held, &mut pairs.entry(key.to_vec()).or_default()[side]);
            }
        }
        self.whole.walked = (there, buf);
        say(&pairs, &mut fx.said) && fx.full.is_none() && self.whole.fail.is_none()
    }

    /// Refuses `ask` by the app's check, with `code`: past its stream's
    /// check, as any final refusal is (`Group::refuse`). A batch is refused
    /// for its first item on `row`, the row's key the check refused.
    pub(crate) fn refuse_checked(&mut self, c: &mut Chunks, ask: &Ask<'_>, code: u8, row: &[u8], fx: &mut Effects) {
        let Item::Write(w) = &ask.parts.item else { return };
        match self.fit(RECORD_MOST + len64(w.change.rows().bytes())) {
            Fit::Full => fx.full = Some(0),
            Fit::Wait => retry(ask.reply, ask.parts.copy, 0, fx),
            Fit::Fits | Fit::Never => {
                let Some(seat) = self.admit(ask, w, fx) else { return };
                let mut items = (0u64..).zip(core::iter::once(Ok(*w)).chain(w.more()));
                let on = |m: &Write<'_>| ask.parts.count > 1 && m.change.rows().bytes() == row;
                let item = items.find_map(|(n, m)| Some((n, m.ok().filter(on)?)));
                match item {
                    Some(item) => self.refuse_nth(c, ask, item, seat, Fail::Refused { code }, fx),
                    None => self.refuse_item(c, ask, w, seat, Fail::Refused { code }, fx),
                }
            }
        }
    }
}
