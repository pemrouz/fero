//! A gain, a loss, a dropped proposal and a cut of leadership (DESIGN 2.6,
//! 2.7; the leader-path page's E5, E8, E9 and E10), step B7.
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
//! it: each tail row's place, its stream and its slot, and the writer
//! time (`writer-judging.5`, the reset). So a loss costs the tail, never a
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
//! sequence and the writer time go back to their applied layers, since a
//! follower's apply moves only those; the places, whose log end the
//! apply writes too, are never walked. Then each entry of the tail, the
//! log past the applied state, is folded from its own bytes, in order.
//! Per record: its slot's sequence at the log end raised to the record's;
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
use wire::record::{Body, Outcome};
use wire::Version;

use crate::apply::{check_head, kept, parts, version};
use crate::chunks::Chunks;
use crate::effect::{Answer, Effects};
use crate::end::{after, may_hold};
use crate::group::Group;
use crate::index::Id;
use crate::input::Entry;
use crate::judge::CONFLICT;
use crate::lapse::ends;
use crate::place::KeyWords;
use crate::streams::Side;
use crate::tail::{Bytes, Kind, Row, Spot};

/// The refusal a deposed leader gives every answer still waiting: it cannot
/// know whether the record will commit (SHAPES 11.7).
pub(crate) const UNKNOWN: u8 = 91;
/// The refusal of a write dropped while no leader is known (SHAPES 11.7).
pub(crate) const NO_LEADER: u8 = 140;
/// The refusal of a write dropped by a leader transfer, naming its target
/// (SHAPES 11.7).
pub(crate) const MOVED: u8 = 141;

impl Group {
    /// E8: this copy leads in `term`. Its log end is built again from the
    /// applied state and `tail`, every entry of the log past it.
    ///
    /// # Panics
    /// On a copy that leads already ([`crate::Input::Lost`] comes first),
    /// while an answer waits on a record judged before the gain, and at
    /// each fault the fold of an entry names (`batch-checksum.1`, a head
    /// that does not match, an insert; a take record is none since D1).
    pub(crate) fn gained(&mut self, c: &mut Chunks, term: u64, tail: &[Entry<'_>]) {
        assert!(
            self.term.is_none(),
            "kernel: a gain of term {term} on a copy that leads in term {:?}; Input::Lost comes first",
            self.term
        );
        let mut waits = self.open.count > 0;
        self.tail.waiting(&mut |_, _| waits = true);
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
        self.expiry.now = None;
        self.expiry.build();
    }

    /// E9: this copy leads no more. Every answer waiting goes as
    /// `unknown`, and the log end goes back to the applied state.
    ///
    /// # Panics
    /// On a copy that leads in no term.
    pub(crate) fn lost(&mut self, c: &mut Chunks, fx: &mut Effects) {
        assert!(self.term.is_some(), "kernel: a loss on a copy that leads in no term; Input::Gained comes first");
        // Each answer waiting is `unknown`. Off, each goes as it would
        // have once its record committed (the leader-path page's plant
        // X6).
        #[allow(unused_assignments)]
        let mut unknown = false;
        rule!("writer-judging.3", {
            unknown = true;
        });
        self.tail.waiting(&mut |a, hand| {
            let a =
                if unknown { Answer { code: UNKNOWN, version: None, current: None, skipped: false, ..a } } else { a };
            fx.give(a, hand);
        });
        // This term's running calls go: no run can end here any more.
        self.calls.lost(fx);
        // The table of ends ordered by time goes, and W with it.
        self.expiry.drop_heap();
        self.reset_end(c, false);
        self.drop_overlay();
        // Rows judged in this term never apply in another. Off, the rows
        // of the batches appended stay, and the apply matches them to an
        // entry by its index alone (the leader-path page's plant M3).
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
        let code = if target.is_some() { MOVED } else { NO_LEADER };
        // A plain write's answer names the transfer's target; an answer to
        // a copy of a call or to a handed-in write is `unknown` (DESIGN
        // 2.7).
        let d = self.tail.drop_answers(&mut |a, call, hand| {
            let a = if call {
                Answer { code: UNKNOWN, version: None, current: None, skipped: false, ..a }
            } else {
                Answer { code, version: None, current: None, skipped: false, server: target, ..a }
            };
            fx.give(a, hand);
        });
        // The calls whose take record went with the batch leave, while the
        // batch rows still say which batches were appended.
        self.calls.dropped(d.number, &self.tail, fx);
        // The log end is built again without the batch dropped. Off, the
        // log end it built stays: only its rows, and the open batch's,
        // leave the tail (the leader-path page's plant D1).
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
            // the log end holds now (spec/SURFACE.md 5.13 pick 5).
            self.expiry.build();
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
    /// left the overlay), its stream's log-end layer and its slot's
    /// sequence; and the writer time. With `all`, every stream's and every
    /// slot's too, as at a gain's start. It counts the tail rows it walks,
    /// and the chunks count the places it reads and writes (PK7).
    fn reset_end(&mut self, c: &mut Chunks, all: bool) {
        let Group { overlay, seq, streams, time, tail, lapses, expiry, .. } = self;
        let mut rows = 0u64;
        // Off, the log end stays as it was (the leader-path page's plant
        // M2r).
        rule!("writer-judging.5", {
            if all {
                streams.reset_ends();
                seq.reset_ends();
            }
            // The sessions ended past the applied state: a fold of what is
            // left of the tail puts back those still in it (DESIGN 6, L1's
            // pick 3).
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
                    // Its end too (`writer-time.4`).
                    if pl.ends() {
                        expiry.reset(c, p);
                    }
                }
                streams.reset_end(r.sid);
                seq.reset_end(r.slot);
            }
            time.end = time.applied;
        });
        self.count_reset(rows);
    }

    /// Drops the overlay: every key in it leaves, with its key index entry.
    fn drop_overlay(&mut self) {
        // Off, the overlay's keys and their log-end facts stay (the
        // leader-path page's plant X3).
        rule!("writer-judging.5", {
            self.overlay.clear(&mut self.index);
            // Its keys' ends go with it (`writer-time.4`).
            self.expiry.clear_overlay();
        });
    }

    /// Folds each entry of `tail` into the log end, in order, and sets the
    /// offset the next batch sealed starts at.
    fn fold_tail(&mut self, c: &mut Chunks, tail: &[Entry<'_>]) {
        let mut base = self.next;
        // Off, nothing past the applied state is folded (the leader-path
        // page's plant M2).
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
        let mine = self.term == Some(e.term);
        let Group { opts, index, big, room, overlay, seq, streams, time, tail, lapses, expiry, .. } = self;
        let batch = match room.read(e.data) {
            Ok(b) => b,
            Err(why) => panic!("batch-checksum.1: entry {} of the tail does not read as a batch: {why:?}", e.index),
        };
        let head = batch.head();
        check_head(opts, e, &head, base, "at the log end");
        time.end = time.end.max(head.time);
        let mask = u16::try_from(opts.slots - 1).expect("kernel: at most 65,536 slots");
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
                assert!(
                    u32::from(slot) < opts.bare_slots(),
                    "srchi-marks.12: entry {}'s bare mark names slot {slot}, past this group's {}",
                    e.index,
                    opts.bare_slots()
                );
                seq.set_end(slot, seq.end(slot).max(rec.seq));
                let sid = streams.find(slot, numbers.stream);
                let k = kept(&rec.body, numbers.number, version(e.index, rec.seq), Version::ZERO, e.index);
                streams.note(sid, Side::End, numbers.floor, k, true);
                tail.push_folded(Row {
                    seq: rec.seq,
                    number: numbers.number,
                    floor: numbers.floor,
                    sid,
                    slot,
                    kind: Kind::Mark,
                    spot: Spot::None,
                    path: Bytes::default(),
                    value: Bytes::default(),
                    version: Version::ZERO,
                    reply: None,
                });
                rows += 1;
                continue;
            }
            let Some((row, numbers, change)) = parts(&rec.body) else { continue };
            let v = version(e.index, rec.seq);
            let slot = row.slot(mask).unwrap_or_default();
            seq.set_end(slot, seq.end(slot).max(rec.seq));
            let key = row.bytes();
            let h = index.hash(key);
            let kw = KeyWords::pack(key);
            let found = index.find(h, |id| match id {
                Id::Row(r) => c.place(r).key_is(big, &kw),
                Id::Overlay(o) => overlay.key_is(o, key),
            });
            // The key's log-end facts before this record.
            let (before, here, mut spot) = match found {
                Ok(Id::Row(r)) => (c.place(r).end(), c.place(r).here_at_end(), Spot::Row(r)),
                Ok(Id::Overlay(o)) => {
                    let (end, there) = overlay.end(o);
                    (end, there, Spot::Overlay(o))
                }
                Err(_) => (Version::ZERO, false, Spot::None),
            };
            let sid = streams.find(slot, numbers.stream);
            // A session's end raises no mark and keeps no answer: the
            // session is ended at the log end (DESIGN 6, L1's pick 5).
            if let Some(session) = ends(&rec.body) {
                lapses.ended_at_end(session);
            } else {
                let k = kept(&rec.body, numbers.number, v, before, e.index);
                streams.note(sid, Side::End, numbers.floor, k, true);
            }
            let (kind, answer, path, value) = match (change, &rec.body) {
                (Some(ch), _) => {
                    let remove = match ch.ty() {
                        Type::Update => false,
                        Type::Remove => true,
                        Type::Insert => panic!(
                            "kernel: entry {} holds an insert, which this group's judge never takes (DESIGN 2.5)",
                            e.index
                        ),
                    };
                    let (whole, holds) = (ch.path().left() == 0, ch.holds(wire::value::BYTES));
                    // A whole-row set's end, field 12 (`writer-time.4`): a
                    // whole-row record moves the row's end at the log end
                    // to it, or clears it; a field record keeps it.
                    let ending = rec.expiry();
                    let ends = if remove { 0 } else { ending.unwrap_or(0) };
                    // Whether bytes may sit in the key's records past its
                    // applied version, as the judge sets it (DESIGN 2.5).
                    if let Some((ve, there)) = after(here, whole, remove, v) {
                        match found {
                            Ok(Id::Row(r)) => {
                                let p = c.place_mut(r);
                                let settled = p.end() == p.applied();
                                let bytes = may_hold(p.bytes_applied(), p.bytes_pending(), settled, holds);
                                p.set_end(ve, there);
                                p.set_bytes_pending(bytes);
                                // Only a row that has an end or gets one
                                // reaches its place again (PK7).
                                if whole && (ends != 0 || p.ends()) {
                                    let (a, _) = expiry.of(c, r);
                                    expiry.put(c, r, (a, ends));
                                }
                            }
                            Ok(Id::Overlay(o)) => {
                                let bytes = may_hold(false, overlay.bytes(o), false, holds);
                                overlay.set_end(o, ve, there);
                                overlay.set_bytes(o, bytes);
                                if whole {
                                    expiry.put_overlay(o, ends);
                                }
                            }
                            Err(hole) => {
                                let id = overlay.put(key, h, ve, there);
                                overlay.set_bytes(id, holds);
                                index.put(hole, Id::Overlay(id));
                                spot = Spot::Overlay(id);
                                if whole {
                                    expiry.put_overlay(id, ends);
                                }
                            }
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
                    let kind = if remove {
                        Kind::Remove
                    } else if ending.is_some() {
                        Kind::Ending(holds)
                    } else {
                        Kind::Update(holds)
                    };
                    (kind, v, path, value)
                }
                (None, Body::Outcome { outcome: Outcome::Nothing, .. }) => {
                    (Kind::Nothing(false), before, Bytes::default(), Bytes::default())
                }
                // A room write that made no record answers its own version
                // (spec/SURFACE.md 5.9, "The answers").
                (None, Body::Outcome { outcome: Outcome::RoomNothing, .. }) => {
                    (Kind::Nothing(true), v, Bytes::default(), Bytes::default())
                }
                (None, Body::Outcome { outcome: Outcome::Refusal(code), .. }) => {
                    let current = if *code == CONFLICT { before } else { Version::ZERO };
                    (Kind::Refusal(*code), current, Bytes::default(), Bytes::default())
                }
                // A take record names no place: its key is a call's path,
                // and it changes no row. Its fold makes no running call:
                // that call ran under the leader that took it.
                (None, _) => {
                    spot = Spot::None;
                    (Kind::Call, Version::ZERO, Bytes::default(), Bytes::default())
                }
            };
            if let Spot::Overlay(o) = spot {
                overlay.hold(o);
            }
            tail.push_folded(Row {
                seq: rec.seq,
                number: numbers.number,
                floor: numbers.floor,
                sid,
                slot,
                kind,
                spot,
                path,
                value,
                version: answer,
                reply: None,
            });
            rows += 1;
        }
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
        #[cfg(feature = "switch")]
        rule::switch_all_on();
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
            ("x", &["c", "d", "e"], Some(6), None, 2, 0),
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
}
