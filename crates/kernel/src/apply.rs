//! The apply (DESIGN 2.2, 2.6; the leader-path page's E7 and E11): each
//! committed entry applied once, in index order, its records in offset
//! order (`fold-all.1`).
//!
//! **From bytes** (step B4). The apply reads the entry's own bytes with
//! `wire::batch::read`: the length, then the checksum, then the head and
//! every record strictly. It is the one check this copy makes of the
//! entry's bytes (`batch-checksum.1`), so the simulator's adapter makes
//! none. Then it checks the head against the entry and this group: the
//! resource, the group, the entry's term and the next record's offset. A
//! batch that fails a check is a kernel fault, named: Raft committed an
//! entry this group did not write, or the log lost an entry, and no
//! answer the kernel could give would be right.
//!
//! **Keys hashed first.** A follower hashes every change's key in the
//! batch first, then applies the records in order, each found in the key
//! index by its hash. The key is the row key's list of steps as the
//! record holds it, its count first (SHAPES 5.1 field 2), which is also
//! what a place holds as its key.
//!
//! **A new key** (`row-store.1`). A whole-row set looks its key up in the
//! key index before it makes a new place, so a key has one place. A key
//! with no place that a field write, a field remove or a remove names
//! changes nothing. A key the judge took with no place is in the overlay
//! (step B5), and the key index names its overlay id: its first whole-row
//! set applied makes its place, the index entry then names the place with
//! no new hash, and the key leaves the overlay (DESIGN 2.6). The judge
//! takes no insert (DESIGN 2.5), so an insert in an entry is a fault.
//!
//! **The tables.** Each record, a change or an outcome, moves its slot's
//! applied sequence and notes its number in its writer's stream, with the
//! answer a repeat of it gets (`stream-numbers.5`); the batch's writer
//! time moves the applied time. Only the applied layer moves: the judge's
//! layer at the log end is its own until step B7's gain builds it.
//!
//! **The log end** (DESIGN 2.6). No copy leads until step B7, but the
//! judge runs on any copy since step B5, so a copy may hold log-end facts
//! past what it applies. The apply writes a place's log-end facts only
//! when they are not past the record: a copy that never judged writes
//! both versions, the applied and the log end's, and both presences, as
//! the model's follower does, while one that judged keeps its log end, as
//! the model's leader does. A key that leaves the overlay takes the
//! overlay's facts. The leader's apply from the judge's tail rows, which
//! hashes no key and reads no record (`row-store.2`, CP4), is step B6's.
//!
//! **Notices.** Each record that moved a row's version makes one notice:
//! the change's type, whether it left the row as it was, the row's number
//! and its version (SHAPES 10.6). Nothing listens before step B8, so a
//! notice carries no bytes (CP5). They go into the group's window, which
//! step B8's take hands on; [`Effects::made`] counts them.

use alloc::vec::Vec;

use rule::rule;
use wire::batch::read;
use wire::change::{Change, Steps, Type};
use wire::num::ix;
use wire::record::{Body, Numbers, Outcome};
use wire::{Keys, Version};

use crate::chunks::Chunks;
use crate::effect::{Effects, Notice};
use crate::fold::{fold, Buffers, Folded};
use crate::group::Group;
use crate::index::{hash, Id};
use crate::input::Entry;
use crate::judge::CONFLICT;
use crate::place::KeyWords;
use crate::streams::Kept;

/// The buffers the apply reuses, entry after entry.
#[derive(Debug, Default)]
pub(crate) struct Room {
    /// Where the batch's read keeps a wide object's keys.
    keys: Keys,
    /// The batch's changes' key hashes, in order.
    hashes: Vec<u32>,
    /// The fold's buffers.
    fold: Buffers,
}

impl Group {
    /// E7, E11: applies the next committed entry from its own bytes.
    ///
    /// # Panics
    /// When the entry is not the one after the last applied, when its
    /// bytes do not read as a batch, when the batch's head does not match
    /// the entry and this group, when a record's version has no number, or
    /// on an insert, which no judge takes yet. Each is a kernel fault, and
    /// the panic names it.
    pub(crate) fn apply_bytes(&mut self, c: &mut Chunks, e: Entry<'_>, fx: &mut Effects) {
        assert!(
            e.index == self.applied + 1,
            "fold-all.1: entry {} comes to apply after entry {}; each is applied once, in order",
            e.index,
            self.applied
        );
        self.applied = e.index;
        // A new leader's own empty entry, as the simulator's Raft appends
        // it, holds no records.
        if e.data.is_empty() {
            return;
        }
        let Group { opts, next, share, index, big, window, room, overlay, seq, streams, time, .. } = self;
        let batch = match read(e.data, &mut room.keys) {
            Ok(b) => b,
            Err(why) => panic!("batch-checksum.1: entry {} does not read as a batch: {why:?}", e.index),
        };
        let head = batch.head();
        assert!(
            head.resource == opts.resource && head.group == opts.group,
            "kernel: entry {} holds a batch of group {} of another resource or group, not this group's {}",
            e.index,
            head.group,
            opts.group
        );
        assert!(
            head.term == e.term,
            "kernel: entry {} is of term {}, and its batch says term {}",
            e.index,
            e.term,
            head.term
        );
        assert!(
            head.base == *next,
            "kernel: entry {}'s batch starts at offset {}, and the next record to apply has offset {}",
            e.index,
            head.base,
            *next
        );
        time.apply(head.time);
        let mask = u16::try_from(opts.slots - 1).expect("kernel: at most 65,536 slots");
        room.hashes.clear();
        for rec in batch.records() {
            if let Some((row, ..)) = parts(&rec.body) {
                room.hashes.push(hash(row.bytes()));
            }
        }
        let mut made = 0u32;
        let mut k = 0u32;
        for rec in batch.records() {
            let Some((row, numbers, change)) = parts(&rec.body) else { continue };
            let h = room.hashes[ix(k)];
            k += 1;
            let v = match Version::new(0, rec.seq) {
                Ok(v) => v,
                Err(why) => {
                    panic!("row-version.1: entry {}'s record of sequence {} has no version: {why:?}", e.index, rec.seq)
                }
            };
            // The slot from the partition's step alone, as the judge took
            // it. Off, from the whole row key.
            let slot =
                rule!("record-key.1", row.slot(mask).unwrap_or_default(), off = wire::slot::slot_of(row.bytes(), mask));
            seq.apply(slot, rec.seq);
            let key = row.bytes();
            let whole_set = change.is_some_and(|c| c.path().left() == 0 && c.value().is_some());
            // The key index is looked at before a new place is made, so a
            // key has one place. Off, a whole-row set skips it and makes a
            // place of its own (X2's kernel form, DESIGN 4.1).
            let looked = rule!("row-store.1", true, off = !whole_set);
            let found = looked.then(|| {
                let kw = KeyWords::pack(key);
                index.find(h, |id| match id {
                    Id::Row(r) => c.place(r).key_is(big, &kw),
                    Id::Overlay(o) => overlay.key_is(o, key),
                })
            });
            // The record's number in its writer's stream, with the answer a
            // repeat of it gets: the change's own version, or for an
            // outcome the row's applied version just before it.
            let before = match found {
                Some(Ok(Id::Row(r))) => c.place(r).applied(),
                _ => Version::ZERO,
            };
            let sid = streams.find(slot, numbers.stream);
            // The mark rises with each record applied. Off, it stays.
            let raise = rule!("stream-numbers.5", true, off = false);
            streams.get_mut(sid).applied.note(
                numbers.floor,
                kept(&rec.body, numbers.number, v, before, e.index),
                raise,
            );
            let Some(change) = change else { continue };
            assert!(
                change.ty() != Type::Insert,
                "kernel: entry {} holds an insert, which this group's judge never takes (DESIGN 2.5)",
                e.index
            );
            let (row, folded) = match found {
                Some(Ok(Id::Row(r))) => {
                    let p = c.place_mut(r);
                    let folded = fold(p, big, &mut room.fold, change.path(), change.value(), v);
                    // A log end the judge moved past this record stays; a
                    // follower's is never past it, and meets the applied
                    // facts.
                    if p.end() <= v {
                        p.set_end(p.applied(), p.here_applied());
                    }
                    (r, folded)
                }
                Some(Ok(Id::Overlay(o))) => {
                    // The key leaves the overlay for a place of its own,
                    // with the overlay's log-end facts: its index entry
                    // names the place, with no new hash.
                    let Some(value) = change.value().filter(|_| whole_set) else { continue };
                    let r = share.give(c);
                    c.place_mut(r).make(big, key, value, v, overlay.end(o));
                    index.swap(overlay.hash(o), Id::Overlay(o), Id::Row(r));
                    overlay.leave(o);
                    (r, Folded::Moved { same: false })
                }
                hole => {
                    let Some(value) = change.value().filter(|_| whole_set) else { continue };
                    let r = share.give(c);
                    c.place_mut(r).make(big, key, value, v, (v, true));
                    if let Some(Err(hole)) = hole {
                        index.put(hole, Id::Row(r));
                    }
                    (r, Folded::Moved { same: false })
                }
            };
            if let Folded::Moved { same } = folded {
                let flags = change.ty().code() | if same { Notice::SAME } else { 0 };
                let p = c.place(row);
                window.push(Notice { flags, row, version: p.applied(), gone: !p.here_applied(), bytes: None });
                made += 1;
            }
        }
        *next += u64::from(batch.count());
        fx.made = made;
    }
}

/// A record's row steps, its numbers and its change, or `None` for a
/// record with no row: a bare mark (stage M's), or a kind a reader skips.
fn parts<'a>(body: &Body<'a>) -> Option<(Steps<'a>, Numbers, Option<Change<'a>>)> {
    match *body {
        Body::Change { numbers, change, .. } => Some((change.rows(), numbers, Some(change))),
        Body::Outcome { numbers, row, .. } => Some((row, numbers, None)),
        _ => None,
    }
}

/// The answer kept for a record applied from entry `index`: a change's own
/// version `v`; for a remove of nothing, the row's version `before` it;
/// for a resend's refusal, its code, and for a `conflict` the version it
/// named; for a call taken, `skipped`, since a call's answer is its run's.
fn kept(body: &Body<'_>, number: u64, v: Version, before: Version, index: u64) -> Kept {
    let (code, version, current, skipped) = match *body {
        Body::Outcome { outcome: Outcome::Nothing, .. } => (0, Some(before), None, false),
        Body::Outcome { outcome: Outcome::CallTaken, .. } => (0, None, None, true),
        Body::Outcome { outcome: Outcome::Refusal(code), .. } => {
            (code, None, (code == CONFLICT).then_some(before), false)
        }
        _ => (0, Some(v), None, false),
    };
    Kept { number, code, skipped, version, current, at: index }
}

#[cfg(test)]
mod tests {
    use alloc::vec;
    use alloc::vec::Vec;

    use wire::batch::{begin, seal, Head};
    use wire::change::{put_change, Type};
    use wire::edit::Step;
    use wire::record::{put_change_record, Numbers};
    use wire::value::{put_value, Value};
    use wire::{Keys, Reader, Version};

    use crate::{Chunks, Effects, Entry, Group, GroupOpts, Input, Notice};

    const OPTS: GroupOpts = GroupOpts { resource: [7; 16], group: 0, slots: 16 };

    /// One record on row `"r"`: its type, its field path, and its value's
    /// bytes or none.
    type Rec<'a> = (Type, &'a [Step<'a>], Option<&'a [u8]>);

    /// A batch at `base` of term 1, its records' sequences from `base` on.
    fn batch(base: u64, recs: &[Rec<'_>]) -> Vec<u8> {
        let mut out = Vec::new();
        begin(&mut out);
        for (seq, &(ty, path, value)) in (base..).zip(recs) {
            let mut bytes = Vec::new();
            let mut keys = Keys::new();
            put_change(&mut bytes, &[Step::Text("r")], path, None, value);
            let change = Reader::new(&bytes).change(ty, false, &mut keys).unwrap();
            put_change_record(&mut out, seq, &Numbers { stream: 1, number: seq, floor: 0 }, &change);
        }
        let count = u32::try_from(recs.len()).unwrap();
        seal(&mut out, &Head { resource: OPTS.resource, group: 0, term: 1, base, time: 0 }, count).unwrap();
        out
    }

    fn v(seq: u64) -> Version {
        Version::new(0, seq).unwrap()
    }

    /// Each notice in the window: its flags, row and version, in order.
    #[test]
    fn each_record_that_moves_a_version_makes_one_notice() {
        #[cfg(feature = "switch")]
        rule::switch_all_on();
        let mut g = Group::new(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        let a = [Step::Text("a")];
        let b = [Step::Text("b")];
        let one: &[u8] = &[8, 1, 1, b'a', 5, 2];
        let two: &[u8] = &[5, 4];
        let recs = [
            // Before the row is there: nothing.
            (Type::Update, &a[..], Some(two)),
            (Type::Remove, &[][..], None),
            // The row made, written, written the same, a field removed,
            // a missing field removed, then the row removed.
            (Type::Update, &[][..], Some(one)),
            (Type::Update, &a[..], Some(two)),
            (Type::Update, &a[..], Some(two)),
            (Type::Remove, &a[..], None),
            (Type::Remove, &b[..], None),
            (Type::Remove, &[][..], None),
        ];
        let data = batch(1, &recs);
        g.step(&mut c, Input::Apply(Entry { index: 1, term: 1, data: &data }), &mut fx);
        assert_eq!(fx.made, 6);
        let (u, r, same) = (Type::Update.code(), Type::Remove.code(), Notice::SAME);
        let got: Vec<_> = g.window.iter().map(|n| (n.flags, n.row, n.version, n.bytes)).collect();
        let want = [
            (u, 0, v(3), None),
            (u, 0, v(4), None),
            (u | same, 0, v(5), None),
            (r, 0, v(6), None),
            (r | same, 0, v(7), None),
            (r, 0, v(8), None),
        ];
        assert_eq!(got, want);
        // A second entry adds to the window, and a whole set brings the
        // row back in its old place.
        let data = batch(9, &[(Type::Update, &[][..], Some(two))]);
        g.step(&mut c, Input::Apply(Entry { index: 2, term: 1, data: &data }), &mut fx);
        assert_eq!((fx.made, g.window.len()), (1, 7));
        assert_eq!(g.window[6], Notice { flags: u, row: 0, version: v(9), gone: false, bytes: None });
    }

    /// A field remove shares a whole remove's change type, but only a whole
    /// remove takes the row out, so only its notice says the row is gone.
    #[test]
    fn a_notice_says_the_row_is_gone_only_after_a_whole_remove() {
        #[cfg(feature = "switch")]
        rule::switch_all_on();
        let mut g = Group::new(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        let a = [Step::Text("a")];
        let z = [Step::Text("z")];
        let row: &[u8] = &[8, 2, 1, b'a', 5, 2, 1, b'b', 5, 4];
        let recs = [
            (Type::Update, &[][..], Some(row)),
            (Type::Remove, &a[..], None),
            (Type::Remove, &z[..], None),
            (Type::Remove, &[][..], None),
            (Type::Remove, &[][..], None),
            (Type::Update, &[][..], Some(row)),
        ];
        let data = batch(1, &recs);
        g.step(&mut c, Input::Apply(Entry { index: 1, term: 1, data: &data }), &mut fx);
        let (u, r) = (Type::Update.code(), Type::Remove.code());
        let got: Vec<_> = g.window.iter().map(|n| (n.flags & Notice::TYPE, n.same(), n.removed())).collect();
        let want = [(u, false, false), (r, false, false), (r, true, false), (r, false, true), (u, false, false)];
        assert_eq!(got, want, "a field remove reads as a removed row");
    }

    /// A whole-row set leaves the row as it was when the row is there and
    /// its whole value is the value set, by `Object.is` (SHAPES 10.6), as
    /// `data` 5's lane reads it: a null over a null, the same number. An
    /// equal object is a change, and a set that makes the row is never the
    /// same, even of undefined.
    #[test]
    fn a_whole_set_of_the_rows_own_value_leaves_it_as_it_was() {
        #[cfg(feature = "switch")]
        rule::switch_all_on();
        let mut g = Group::new(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        let null: &[u8] = &[1];
        let undefined: &[u8] = &[2];
        let two: &[u8] = &[5, 4];
        let obj: &[u8] = &[8, 1, 1, b'a', 5, 2];
        let whole = |value| (Type::Update, &[][..], Some(value));
        let recs = [
            whole(null),
            whole(null),
            whole(two),
            whole(two),
            whole(obj),
            whole(obj),
            (Type::Remove, &[][..], None),
            whole(undefined),
            whole(undefined),
        ];
        let data = batch(1, &recs);
        g.step(&mut c, Input::Apply(Entry { index: 1, term: 1, data: &data }), &mut fx);
        let (u, r, same) = (Type::Update.code(), Type::Remove.code(), Notice::SAME);
        let got: Vec<_> = g.window.iter().map(|n| (n.flags, n.version)).collect();
        let flags = [u, u | same, u, u | same, u, u, r, u, u | same];
        let want: Vec<_> = (1..).zip(flags).map(|(seq, f)| (f, v(seq))).collect();
        assert_eq!(got, want);
        // The row holds the value set, at the last version.
        let mut out = Vec::new();
        let p = c.place(0);
        assert_eq!((p.value(&g.big, &mut out), p.applied(), p.here_applied()), (undefined, v(9), true));
    }

    /// A value's bytes (SHAPES 4).
    fn enc(value: &Value) -> Vec<u8> {
        let mut out = Vec::new();
        put_value(&mut out, value);
        out
    }

    /// Each way a fold can go gives its notice's flags and version: a leaf
    /// written as it was, one written in place, `undefined` over a missing
    /// field (the same, through `set_at`'s copy), one of another length, a
    /// missing field removed, a field removed, and a whole remove. A
    /// refused edit, a second whole remove and a field edit on the removed
    /// row make no notice and keep the row's version.
    #[test]
    fn each_way_a_fold_goes_gives_its_flags_and_version() {
        #[cfg(feature = "switch")]
        rule::switch_all_on();
        let mut g = Group::new(&OPTS);
        let (mut c, mut fx) = (Chunks::new(), Effects::new());
        let list = Value::Array(vec![Value::Int(1)]);
        let row = enc(&Value::Object(vec![("a".into(), Value::Int(1)), ("l".into(), list)]));
        let (one, two, undefined) = (enc(&Value::Int(1)), enc(&Value::Int(2)), enc(&Value::Undefined));
        let long = enc(&Value::Text("a longer leaf".into()));
        let (a, b, z) = ([Step::Text("a")], [Step::Text("b")], [Step::Text("z")]);
        let item = [Step::Text("l"), Step::Number(0)];
        let recs = [
            (Type::Update, &[][..], Some(&row[..])),
            (Type::Update, &a[..], Some(&one[..])),
            (Type::Update, &a[..], Some(&two[..])),
            (Type::Update, &b[..], Some(&undefined[..])),
            (Type::Update, &a[..], Some(&long[..])),
            (Type::Remove, &z[..], None),
            (Type::Remove, &a[..], None),
            // An array's item removed: refused.
            (Type::Remove, &item[..], None),
        ];
        let data = batch(1, &recs);
        g.step(&mut c, Input::Apply(Entry { index: 1, term: 1, data: &data }), &mut fx);
        let (u, r, same) = (Type::Update.code(), Type::Remove.code(), Notice::SAME);
        let got: Vec<_> = g.window.iter().map(|n| (n.flags, n.version, n.removed())).collect();
        let want = [
            (u, v(1), false),
            (u | same, v(2), false),
            (u, v(3), false),
            (u | same, v(4), false),
            (u, v(5), false),
            (r | same, v(6), false),
            (r, v(7), false),
        ];
        assert_eq!((fx.made, &got[..]), (7, &want[..]));
        let p = c.place(0);
        let mut out = Vec::new();
        let kept = enc(&Value::Object(vec![("l".into(), Value::Array(vec![Value::Int(1)]))]));
        assert_eq!((p.value(&g.big, &mut out), p.applied(), p.here_applied()), (&kept[..], v(7), true));
        let recs = [
            (Type::Remove, &[][..], None),
            (Type::Remove, &[][..], None),
            (Type::Update, &a[..], Some(&one[..])),
            (Type::Remove, &a[..], None),
        ];
        let data = batch(9, &recs);
        g.step(&mut c, Input::Apply(Entry { index: 2, term: 1, data: &data }), &mut fx);
        assert_eq!((fx.made, g.window.len()), (1, 8));
        let n = g.window[7];
        assert_eq!((n.flags, n.version, n.removed()), (r, v(9), true));
        let p = c.place(0);
        assert_eq!((p.applied(), p.here_applied()), (v(9), false));
    }
}
