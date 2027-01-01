//! A gain, a loss, a dropped proposal and a cut of leadership (DESIGN 2.6,
//! 2.7; the leader-path page's E5, E8, E9 and E10).
//!
//! **What the log end is.** A leader judges at the log end: the applied
//! rows with the records it judged or found past them. Each place, each
//! overlay entry, each stream, each slot's sequence and the writer time
//! hold it beside what was applied. On a leader the log end differs from
//! the applied state only where a tail row names it: its place or overlay
//! entry, its stream and its slot; and the writer time. On a follower the
//! apply writes a place's log end with its applied facts, but a stream's
//! and a slot's only as applied.
//!
//! **A loss** (E9). Every answer still waiting, on a record not yet
//! committed or as a rest, goes now as `unknown`, in the order judged: the
//! copy cannot know whether its entry will commit (`writer-judging.3`).
//! Then the log end goes back to the applied state where the tail names
//! it: each tail row's place, its stream and its slot, each fence a tail
//! row raised (`fences.rs`), and the writer time (`writer-judging.5`, the
//! reset). So a loss costs the tail, never a
//! walk of every place (PK7). The overlay is dropped, and its ids leave
//! the key index (`writer-judging.5`). Every tail row, batch row and rest
//! goes, so a row judged in one term never applies in another
//! (`row-store.9`). The term goes, so a seal panics until the next gain;
//! the open batch's records go; the next batch sealed starts at the
//! applied offset; and the tail's batch numbers count on, so none names a
//! batch that went. Each running call answers `unknown` after the answers
//! that waited, and the set of running calls is empty (`calls.rs`).
//!
//! **A gain** (E8). Before any judgement the log end is built again
//! (`writer-judging.5`). Every stream's log-end layer, every slot's
//! sequence, every fence and the writer time go back to their applied
//! layers, since a follower's apply moves only those; the places, whose log end the
//! apply writes too, are never walked. Then each entry of the tail, the
//! log past the applied state, is folded from its own bytes, in order.
//! Per record: its slot's sequence at the log end raised to the record's;
//! its lock, if it carries one, raising its fence at the log end;
//! its number noted on its stream's log-end layer, with the answer a
//! repeat of it gets and its entry's index; for a change, the key's
//! log-end facts moved on its place, its overlay entry, or a new overlay
//! entry put in the key index; and a tail row with no answer waiting,
//! naming that place or overlay id. Per entry: the writer time raised, the
//! head checked as the apply checks it, and a batch row. An entry of an
//! earlier term applies from its bytes. One of the term this copy leads
//! in, which only a drop folds, is the copy's own: it applies from the
//! rows the fold gave, which are the rows its judge gave. An entry with no
//! bytes, Raft's own at a new term, folds to nothing.
//!
//! **A dropped proposal** (E5, `writer-judging.11`). Raft dropped the
//! newest batch sealed. Each answer resting on it, or on the open batch,
//! goes now: `moved` naming the transfer's target, or `no-leader` when
//! there is none; an answer to a copy of a call goes as `unknown`, and so
//! does each running call whose take record those batches held, which
//! leaves the running calls (`calls.rs`). Each other answer waiting is
//! kept as a rest on its
//! entry's index. Then the log end is built again as at a gain: the reset
//! of what the tail names, the overlay dropped, every tail row and batch
//! row cleared, and the tail folded again. The stream table and the slots
//! are not walked: on a leader their log end differs from the applied
//! one only where a tail row names it.
//!
//! **A cut** (E10). Nothing changes: a cut reaches only a follower's log,
//! and a follower holds no tail row, no batch row and no overlay entry.

use rule::rule;
use wire::batch::HEAD;
use wire::change::Type;
use wire::num::len32;
use wire::record::{Body, Ending, KIND_SYSTEM};
use wire::Version;

use crate::apply::{check_bare, check_head, kept, parts, version};
use crate::batch::Watch;
use crate::chunks::Chunks;
use crate::effect::{Answer, Effects};
use crate::end::after;
use crate::group::Group;
use crate::index::Id;
use crate::input::Entry;
use crate::lapse::ends;
use crate::place::KeyWords;
use crate::streams::Side;
use crate::tail::{Bytes, Kind, Row, Spot};

pub(crate) use wire::code::{MOVED, NO_LEADER, UNKNOWN};

impl Group {
    /// E8: this copy leads in `term`. Its log end is built again from the
    /// applied state and `tail`, every entry of the log past it.
    ///
    /// # Panics
    /// On a copy that leads already ([`crate::Input::Lost`] comes first),
    /// while an answer waits on a record judged before the gain, and at
    /// each fault the fold of an entry names (`batch-checksum.1`, a head
    /// that does not match, an insert; a take record is none).
    pub(crate) fn gained(&mut self, c: &mut Chunks, term: u64, tail: &[Entry<'_>]) {
        assert!(
            self.term.is_none(),
            "kernel: a gain of term {term} on a copy that leads in term {:?}; Input::Lost comes first",
            self.term
        );
        let mut waits = self.open.count > 0;
        self.tail.waiting(&mut |_| waits = true);
        assert!(
            !waits,
            "kernel: a gain of term {term} while answers wait on records judged before it; a copy judges in the \
             term it leads in"
        );
        // A loss left no tail row, unless `row-store.9` was switched off.
        self.tail.clear();
        self.reset_end(c, true);
        self.fold_tail(c, tail);
        self.term = Some(term);
        // The table of ends ordered by time, from the ends the applied rows
        // and the tail's fold leave at the log end; W comes with the term's
        // first seal (`writer-time.4`; spec/SURFACE.md 5.13 picks 1 and 5).
        self.expiry.hook.now = None;
        self.expiry.build();
        // Each fed session's rows tied at the log end go (`presence-rows.6`).
        self.queue_ties();
    }

    /// E9: this copy leads no more. Every answer waiting goes as
    /// `unknown`, and the log end goes back to the applied state.
    ///
    /// # Panics
    /// On a copy that leads in no term.
    pub(crate) fn lost(&mut self, c: &mut Chunks, fx: &mut Effects) {
        assert!(self.term.is_some(), "kernel: a loss on a copy that leads in no term; Input::Gained comes first");
        // Each answer waiting is `unknown`. Off, each goes as it would
        // have once its record committed.
        #[allow(unused_assignments)]
        let mut unknown = false;
        rule!("writer-judging.3", {
            unknown = true;
        });
        self.tail.waiting(&mut |a| {
            let a =
                if unknown { Answer { code: UNKNOWN, version: None, current: None, skipped: false, ..a } } else { a };
            fx.answers.push(a);
        });
        // This term's running calls go: no run can end here any more.
        self.calls.lost(fx);
        self.open.watch.clear();
        // The table of ends ordered by time goes, and W with it, and the
        // sessions whose rows were to go.
        self.expiry.drop_heap();
        self.ties.drop_queue();
        self.reset_end(c, false);
        self.drop_overlay();
        // Rows judged in this term never apply in another. Off, the rows
        // of the batches appended stay, and the apply matches them to an
        // entry by its index alone.
        if rule!("row-store.9", true, off = false) {
            self.tail.clear();
        } else {
            self.tail.keep_appended();
        }
        self.open.count = 0;
        self.next_end = self.next;
        self.term = None;
    }

    /// E5: Raft dropped the newest batch sealed, and `target` is the
    /// server a leader transfer names, if any; `tail` is every entry of the
    /// log past the applied state.
    ///
    /// # Panics
    /// When no batch sealed waits for its place in the log, and at each
    /// fault the fold of an entry names.
    pub(crate) fn dropped(&mut self, c: &mut Chunks, target: Option<u32>, tail: &[Entry<'_>], fx: &mut Effects) {
        self.shifts += 1;
        let code = if target.is_some() { MOVED } else { NO_LEADER };
        // A plain write's answer names the transfer's target; an answer to
        // a copy of a call is `unknown` (DESIGN 2.7).
        let d = self.tail.drop_answers(&mut |a, call| {
            let a = if call {
                Answer { code: UNKNOWN, version: None, current: None, skipped: false, ..a }
            } else {
                Answer { code, version: None, current: None, skipped: false, server: target, ..a }
            };
            fx.answers.push(a);
        });
        // The calls whose take record went with the batch leave, while the
        // batch rows still say which batches were appended.
        self.calls.dropped(d.number, &self.tail, fx);
        // What it took back was at the log end each step that goes on read.
        let calls = &self.calls;
        self.open.watch.retain(|w| calls.find(w.link, w.ask).is_some());
        self.open.watch.iter_mut().for_each(|w| w.moved = Watch::DROPPED);
        // The log end is built again without the batch dropped. Off, the
        // log end it built stays: only its rows, and the open batch's,
        // leave the tail.
        #[allow(unused_assignments)]
        let mut built = false;
        rule!("writer-judging.11", {
            self.expiry.pause();
            self.reset_end(c, false);
            self.drop_overlay();
            self.tail.clear_rows();
            self.open.count = 0;
            self.fold_tail(c, tail);
            // The table of ends ordered by time, built again from the ends
            // the log end holds now (spec/SURFACE.md 5.13 pick 5), and the
            // queue of sessions whose rows go, since a batch dropped may
            // have held their expiries.
            self.expiry.build();
            self.queue_ties();
            built = true;
        });
        if !built {
            self.tail.pop_unplaced(&mut self.overlay);
            self.open.count = 0;
            self.next_end -= u64::from(d.rows);
        }
    }

    /// E10: the log is cut from index `from`. Nothing changes: the cut
    /// reaches only a follower, and a follower holds nothing past what it
    /// applied but the log itself.
    pub(crate) fn cut(&mut self, _from: u64) {}

    /// Puts the log end back to the applied state where the tail names it:
    /// each tail row's place (found through its overlay id once its key
    /// left the overlay), its stream's log-end layer, its slot's sequence
    /// and the fence its record raised; and the writer time. With `all`,
    /// every stream's, every slot's and every fence's too, as at a gain's
    /// start. It counts the tail rows it walks,
    /// and the chunks count the places it reads and writes (PK7).
    fn reset_end(&mut self, c: &mut Chunks, all: bool) {
        let Group { overlay, seq, streams, time, tail, lapses, expiry, ties, fences, .. } = self;
        let mut rows = 0u64;
        // Off, the log end stays as it was.
        rule!("writer-judging.5", {
            if all {
                streams.reset_ends();
                seq.reset_ends();
                fences.reset_ends();
            } else {
                // The fences a tail row raised, back to the applied layer.
                fences.reset_raised();
            }
            // The sessions ended past the applied state: a fold of what is
            // left of the tail puts back those still in it (DESIGN 6).
            lapses.reset_end();
            for r in tail.every_row() {
                rows += 1;
                let place = match r.spot {
                    Spot::Row(p) => Some(p),
                    Spot::Overlay(o) => overlay.moved(o),
                    Spot::None => None,
                };
                if let Some(p) = place {
                    let pl = c.place_mut(p);
                    pl.set_end(pl.applied(), pl.here_applied());
                    // Its end and its tie too (`writer-time.4`,
                    // `presence-rows.4`).
                    let tied = pl.tied();
                    if pl.ends() {
                        expiry.reset(c, p);
                    }
                    if tied {
                        ties.reset(c, p);
                    }
                }
                streams.reset_end(r.sid);
                seq.reset_end(r.slot);
            }
            time.end = time.applied;
        });
        self.shut.reset_end();
        self.count_reset(rows);
    }

    /// Drops the overlay: every key in it leaves, with its key index entry.
    fn drop_overlay(&mut self) {
        // Off, the overlay's keys and their log-end facts stay.
        rule!("writer-judging.5", {
            self.overlay.clear(&mut self.index);
            // Its keys' ends and ties go with it (`writer-time.4`,
            // `presence-rows.4`).
            self.expiry.clear_overlay();
            self.ties.clear_overlay();
        });
    }

    /// Folds each entry of `tail` into the log end, in order, and sets the
    /// offset the next batch sealed starts at.
    fn fold_tail(&mut self, c: &mut Chunks, tail: &[Entry<'_>]) {
        let mut base = self.next;
        // Off, nothing past the applied state is folded.
        rule!("writer-judging.5", {
            for &e in tail {
                base = self.fold_entry(c, e, base);
            }
        });
        self.next_end = base;
    }

    /// Folds entry `e`, whose first record has offset `base`, into the log
    /// end: a tail row for each record with a row or a bare mark, then a
    /// batch row for the entry. Gives the offset past its records.
    ///
    /// # Panics
    /// When its bytes do not read as a batch, when its head does not match
    /// the entry, this group or `base`, on an insert, which no judge takes,
    /// and on a bare mark to a slot past the group's count or `wire`'s
    /// 4,096, which no judge of this group takes.
    fn fold_entry(&mut self, c: &mut Chunks, e: Entry<'_>, base: u64) -> u64 {
        if e.data.is_empty() {
            return base;
        }
        // Only this copy writes entries of the term it leads in.
        let ours = self.term == Some(e.term);
        let Group {
            opts,
            index,
            big,
            room,
            overlay,
            seq,
            streams,
            time,
            tail,
            lapses,
            expiry,
            ties,
            fences,
            keeps_rows,
            shut,
            ..
        } = self;
        let batch = match room.read(e.data) {
            Ok(b) => b,
            Err(why) => panic!("batch-checksum.1: entry {} of the tail does not read as a batch: {why:?}", e.index),
        };
        let head = batch.head();
        check_head(opts, e, &head, base, "at the log end");
        time.end = time.end.max(head.time);
        let mask = opts.mask();
        // Where each record starts in the entry: the batch's records come
        // after its head.
        let mut at = HEAD;
        let mut rows = 0u32;
        for rec in batch.records() {
            let start = at;
            at += len_of(rec.bytes);
            if let Body::Mark { numbers, slot } = rec.body {
                // A bare mark has no key and no place: its slot's sequence
                // and its stream's mark are raised at the log end, and its
                // tail row lets an entry this copy leads in apply it from
                // the row (the deriver's design, 2.9).
                check_bare(opts, e.index, slot);
                seq.set_end(slot, seq.end(slot).max(rec.seq));
                let sid = streams.find(slot, numbers.stream);
                let k = kept(&rec.body, numbers.number, version(e.index, rec.seq), Version::ZERO, e.index);
                streams.note(sid, Side::End, numbers.floor, k, true);
                tail.push_silent(Row::new(rec.seq, &numbers, sid, slot, Kind::Mark));
                rows += 1;
                continue;
            }
            let Some((row, numbers, change)) = parts(&rec.body) else {
                if matches!(rec.body, Body::Skipped { kind: KIND_SYSTEM }) {
                    shut.at_end(rec.bytes);
                }
                continue;
            };
            let v = version(e.index, rec.seq);
            let slot = row.slot(mask).unwrap_or_default();
            seq.set_end(slot, seq.end(slot).max(rec.seq));
            // Its lock raises the fence at the log end, kept with the tail
            // row this record pushes (`fence-tokens.2`).
            if let Some(l) = rec.lock() {
                fences.raise_end(slot, l.name, l.token, tail.pushed(), None);
            }
            let key = row.bytes();
            // A group that keeps no rows reads and keeps no key at the log
            // end (`stream-rows.1`; `rowless.rs`).
            let found = keeps_rows.then(|| {
                let h = index.hash(key);
                let kw = KeyWords::pack(key);
                let found = index.find(h, |id| match id {
                    Id::Row(r) => c.place(r).key_is(big, &kw),
                    Id::Overlay(o) => overlay.key_is(o, key),
                });
                (h, found)
            });
            // The key's log-end facts before this record.
            let (before, here, mut spot) = match found {
                Some((_, Ok(Id::Row(r)))) => (c.place(r).end(), c.place(r).here_at_end(), Spot::Row(r)),
                Some((_, Ok(Id::Overlay(o)))) => {
                    let (end, there) = overlay.end(o);
                    (end, there, Spot::Overlay(o))
                }
                Some((_, Err(_))) | None => (Version::ZERO, false, Spot::None),
            };
            let sid = streams.find(slot, numbers.stream);
            // A session's end raises no mark and keeps no answer: the
            // session is ended at the log end (DESIGN 6).
            if let Some(session) = ends(&rec.body) {
                lapses.ended_at_end(session);
            } else {
                let k = kept(&rec.body, numbers.number, v, before, e.index);
                streams.note(sid, Side::End, numbers.floor, k, true);
            }
            let (kind, path, value) = match change {
                Some(ch) => {
                    let remove = match ch.ty() {
                        Type::Update => false,
                        Type::Remove => true,
                        Type::Insert => panic!(
                            "kernel: entry {} holds an insert, which this group's judge never takes (DESIGN 2.5)",
                            e.index
                        ),
                    };
                    let (whole, holds) = (ch.path().left() == 0, ch.holds(wire::value::BYTES));
                    // A whole-row set's end and length, fields 12 and 15
                    // (`writer-time.4`): a whole-row record moves the row's
                    // at the log end to them, or clears them; a field
                    // record keeps them.
                    let ending = rec.ending();
                    let ends = if remove { Ending::NONE } else { ending.unwrap_or_default() };
                    // And its tie, bit 1 (`presence-rows.4`), the same way.
                    let tie = if !remove && rec.tied() { numbers.stream } else { 0 };
                    if let Some((ve, there)) = after(here, whole, remove, v) {
                        match found {
                            Some((_, Ok(Id::Row(r)))) => {
                                let p = c.place_mut(r);
                                p.move_end(ve, there, holds);
                                // Only a row that has an end or gets one
                                // reaches its place again (PK7).
                                let tied = p.tied();
                                if whole && (!ends.is_none() || p.ends()) {
                                    expiry.put_end(c, r, ends);
                                }
                                if whole && (tie != 0 || tied) {
                                    ties.put_end(c, r, tie);
                                }
                            }
                            Some((_, Ok(Id::Overlay(o)))) => {
                                overlay.move_end(o, ve, there, holds);
                                if whole {
                                    expiry.put_overlay(o, ends);
                                    ties.put_overlay(o, tie);
                                }
                            }
                            Some((h, Err(hole))) => {
                                let id = overlay.put(key, h, ve, there);
                                overlay.set_bytes(id, holds);
                                index.put(hole, Id::Overlay(id));
                                spot = Spot::Overlay(id);
                                if whole {
                                    expiry.put_overlay(id, ends);
                                    ties.put_overlay(id, tie);
                                }
                            }
                            None => {}
                        }
                    }
                    // The change's bytes end the record, before any fields
                    // this reader steps over: its row key, its field path,
                    // then its value, as the record writer gives them. An
                    // expiry's reason's byte comes after them.
                    let reason = u32::from(rec.reason().is_some());
                    let end = start + len_of(rec.bytes) - len_of(rec.tail) - reason;
                    let from = end - len_of(ch.bytes());
                    let path = Bytes { at: from + len_of(ch.rows().bytes()), len: len_of(ch.path().bytes()) };
                    let value = ch.value().map_or(Bytes::default(), |x| Bytes { at: end - len_of(x), len: len_of(x) });
                    let (ends, locks) = (ending.is_some(), rec.lock().is_some());
                    let kind = if remove { Kind::Remove } else { Kind::set(holds, ends, tie != 0, ends && locks) };
                    (kind, path, value)
                }
                None => {
                    let kind = Kind::of(&rec.body);
                    // A take record names no place: its key is a call's
                    // path, and it changes no row. Its fold makes no
                    // running call: that call ran under the leader that
                    // took it.
                    if kind == Kind::Call {
                        spot = Spot::None;
                    }
                    (kind, Bytes::default(), Bytes::default())
                }
            };
            if let Spot::Overlay(o) = spot {
                overlay.hold(o);
            }
            let row = Row::new(rec.seq, &numbers, sid, slot, kind);
            tail.push_silent(Row { spot, path, value, version: kind.named(v, before), ..row });
            rows += 1;
        }
        // One of ours applies from its tail rows only when each record made
        // one, as its seal had it: system records make none, and go to
        // Node from the bytes (`row-store.2`).
        let mine = ours && rows == batch.count();
        tail.fold_batch(e.index, e.term, rows, head.time, mine);
        base + u64::from(batch.count())
    }

    /// Counts the tail rows a reset walked, when the tally is built (PK7).
    #[cfg(feature = "tally")]
    fn count_reset(&mut self, rows: u64) {
        self.tally.reset_rows += rows;
    }

    #[cfg(not(feature = "tally"))]
    #[inline]
    fn count_reset(&mut self, _: u64) {}
}

/// A length in an entry, which is below 4 GiB (SHAPES 5.3 field 1).
fn len_of(b: &[u8]) -> u32 {
    len32(b).expect("kernel: an entry is below 4 GiB")
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use wire::ask::{put_ask_write, AskParts, Guard, Item};
    use wire::change::{Step, Type};
    use wire::value::{put_value, Value};
    use wire::{Keys, Reader, Version};

    use crate::tail::{Batch, Row};
    use crate::{Ask, Chunks, Effects, Entry, Group, GroupOpts, Input, Reply};

    const OPTS: GroupOpts =
        GroupOpts { resource: [7; 16], group: 0, slots: 4, held: (0, 4), key: crate::index::Key::FIXED };

    /// One ask the test makes: its row, field path, value (none for a
    /// remove), guard's sequence, stream and copy.
    type Made = (&'static str, &'static [&'static str], Option<i32>, Option<u64>, u64, u64);

    /// One ask's write: on the row `["p", row]` at `path`, of `value`, or a
    /// remove with none, with a version guard's sequence if any. A whole
    /// row's value is `{ n: value }`, so a field write below it is taken
    /// (`shape-rule.2`).
    fn write(row: &'static str, path: &[&'static str], value: Option<i32>, guard: Option<u64>) -> Vec<u8> {
        let rows = [Step::Text("p"), Step::Text(row)];
        let whole = path.is_empty();
        let path: Vec<Step<'_>> = path.iter().map(|s| Step::Text(s)).collect();
        let value = value.map(|n| {
            let mut out = Vec::new();
            let v = if whole { Value::Object(alloc::vec![("n".into(), Value::Int(n))]) } else { Value::Int(n) };
            put_value(&mut out, &v);
            out
        });
        let ty = if value.is_some() { Type::Update } else { Type::Remove };
        let guard = guard.map_or(Guard::None, |s| Guard::Version(Version::new(0, s).unwrap()));
        let mut out = Vec::new();
        put_ask_write(&mut out, ty, &rows, &path, None, value.as_deref(), guard);
        out
    }

    /// A tail row as two copies can compare it: all but its stream's
    /// number in the stream table, which each copy gives as it finds it,
    /// and its answer, which only the judge's copy waits for.
    fn row(g: &Group, r: &Row) -> (u64, u64, u64, u16, u64, Vec<u8>) {
        let s = g.streams.get(r.sid);
        let facts = alloc::format!("{:?} {:?} {:?} {:?} {:?}", r.kind, r.spot, r.path, r.value, r.version);
        (r.seq, r.number, r.floor, r.slot, s.stream, facts.into_bytes())
    }

    fn batch(b: &Batch) -> (u64, u64, u32, u64) {
        (b.index, b.term, b.rows, b.time)
    }

    /// A gain's fold gives each record of an entry the tail row the judge
    /// gave it when it wrote that record: its sequence, numbers, slot,
    /// stream, kind, place or overlay id, the spans of its field path and
    /// value in the entry, and the version its answer names; and the
    /// entry's batch row its index, term, count and time.
    #[test]
    fn a_fold_gives_the_tail_rows_the_judge_gave() {
        let mut lead = Group::new(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        lead.step(&mut c, Input::Gained { term: 1, tail: &[] }, &mut fx);
        // A whole set of a new key, a field write and a field remove on it
        // in the overlay, a remove of nothing, a resend's conflict, a long
        // path, a whole set again and a whole remove; on two streams.
        let asks: [Made; 8] = [
            ("x", &[], Some(1), None, 1, 0),
            ("x", &["a"], Some(2), None, 1, 0),
            ("x", &["b"], None, None, 2, 0),
            ("y", &[], None, None, 2, 0),
            ("z", &[], Some(5), Some(9), 1, 1),
            ("x", &["c"], Some(6), None, 2, 0),
            ("x", &[], Some(7), None, 1, 0),
            ("x", &[], None, None, 1, 0),
        ];
        let bytes: Vec<Vec<u8>> = asks.iter().map(|a| write(a.0, a.1, a.2, a.3)).collect();
        let mut keys = Keys::new();
        let mut numbers = [0u64; 3];
        let list: Vec<Ask<'_>> = asks
            .iter()
            .zip(&bytes)
            .map(|(a, b)| {
                let s = usize::try_from(a.4).unwrap();
                numbers[s] += 1;
                let n = numbers[s];
                let write = Reader::new(b).ask_write(&mut keys).unwrap();
                let parts = AskParts {
                    stream: a.4,
                    number: n,
                    floor: 0,
                    copy: a.5,
                    before: n - 1,
                    count: 1,
                    item: Item::Write(write),
                };
                Ask { reply: Reply { link: 1, tag: 1, ask: n, session: 1 }, parts }
            })
            .collect();
        lead.step(&mut c, Input::Asks(&list), &mut fx);
        lead.step(&mut c, Input::Seal { clock: 5 }, &mut fx);
        let data = core::mem::take(&mut fx.batch);
        lead.step(&mut c, Input::Appended { index: 1, term: 1 }, &mut fx);
        let mut f = Group::new(&OPTS);
        let mut fc = Chunks::new();
        let tail = [Entry { index: 1, term: 1, data: &data }];
        f.step(&mut fc, Input::Gained { term: 2, tail: &tail }, &mut fx);
        let want: Vec<_> = lead.tail.every_row().map(|r| row(&lead, r)).collect();
        let got: Vec<_> = f.tail.every_row().map(|r| row(&f, r)).collect();
        assert_eq!(want.len(), 8, "every ask made a record");
        assert_eq!(got, want);
        let (lb, fb) = (lead.tail.front().unwrap(), f.tail.front().unwrap());
        assert_eq!(batch(&fb), batch(&lb));
        assert_eq!((lb.mine, fb.mine), (true, false), "the folded entry applies from its bytes");
        assert_eq!((f.next_end, lead.next_end), (9, 9));
    }

    /// A drop's fold of an entry of system records this copy wrote in the
    /// term it leads in gives it the batch row its seal gave: applied from
    /// its bytes, so its records reach Node and count in the group's
    /// offsets. They make no tail row, and an apply from rows skipped them
    /// both: the next record's offset fell one behind the leader that
    /// followed, whose batch then did not start where this copy's apply
    /// stood (a real run's fault, in a leader transfer).
    #[test]
    fn a_drops_fold_applies_system_records_from_their_bytes() {
        let mut lead = Group::new(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        lead.step(&mut c, Input::Gained { term: 1, tail: &[] }, &mut fx);
        let mut body = Vec::new();
        wire::system::put_placement(&mut body, &[1, 2, 3]);
        let mut records = Vec::new();
        wire::system::put_record(&mut records, &body, &[]);
        lead.put_system(&records, 1);
        lead.step(&mut c, Input::Seal { clock: 5 }, &mut fx);
        let first = core::mem::take(&mut fx.batch);
        lead.step(&mut c, Input::Appended { index: 1, term: 1 }, &mut fx);
        assert!(!lead.tail.front().unwrap().mine, "its seal applies it from its bytes");
        // A batch sealed behind it, which Raft drops.
        lead.put_system(&records, 1);
        lead.step(&mut c, Input::Seal { clock: 6 }, &mut fx);
        let entry = Entry { index: 1, term: 1, data: &first };
        lead.step(&mut c, Input::Dropped { target: Some(2), tail: &[entry] }, &mut fx);
        let b = lead.tail.front().unwrap();
        assert_eq!((b.index, b.term, b.rows, b.mine), (1, 1, 0, false), "the fold applies it from its bytes too");
        fx.system.clear();
        lead.step(&mut c, Input::Committed { index: 1 }, &mut fx);
        lead.step(&mut c, Input::Apply(entry), &mut fx);
        assert_eq!(fx.system, records, "its records reach Node");
        assert_eq!((lead.next, lead.next_end), (2, 2), "and count in the offsets");
    }
}
