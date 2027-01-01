//! N-fill (spec/DISK.md 2.15): a copy far behind is given its leader's saved
//! rows, of which Node hears once they came whole. `tests/raft_door.rs` holds
//! when a leader gives them.

use alloc::collections::BTreeMap;

use super::lost::ends;
use super::saves::{founded, life, save};
use super::shape::opened;
use super::subs::sub_msg;
use super::*;
use crate::common::peers::Key;
use crate::common::saves::{self, File};
use kernel::opens::KEEP;
use kernel::saves::TABLES;
use kernel::Fill;
use wire::raft_heal::{put, put_first_chunk, FirstChunk, Message, Snapshot, Verb};
use wire::snapshot::{put_own, Own, OWN};
use wire::tape::Hand;

/// The peer ids of server 0 and of this one, server 1.
const LEADER: u64 = 30;
const ME: u64 = 10;

/// The head of `file`, as `io` hands it once the whole came from server 0,
/// which leads in `term`.
fn came(key: Key, file: &File, term: u64) -> Vec<u8> {
    let (h, _) = wire::snapshot::head(&file.bytes).unwrap();
    let mut m = Vec::new();
    let c = FirstChunk {
        index: h.index,
        term: h.term,
        voters: &[],
        learners: &[],
        size: file.bytes.len() as u64 - OWN,
        last: true,
        bytes: &[],
    };
    put_first_chunk(&mut m, &peers::head(key, LEADER, ME, term), &c).unwrap();
    m
}

/// `file` as the copy of Raft term and vote `hard` holds it, its own lines
/// counted from after `mark`.
fn own(file: &File, hard: (u64, u64), mark: u64) -> File {
    let (h, _) = wire::snapshot::head(&file.bytes).unwrap();
    let mut bytes = Vec::new();
    put_own(&mut bytes, &h.header, &Own { mark, term: hard.0, vote: hard.1 });
    bytes.extend_from_slice(&file.bytes[usize::try_from(OWN).unwrap()..]);
    File { bytes, mark }
}

/// The places a step's frames answer the leader with, each with its group.
fn answers(t: &T) -> Vec<(u16, u64)> {
    let to_it = t.out.frames.iter().filter(|(l, _)| *l == peers::LINK);
    let read = to_it.flat_map(|(_, f)| frame::read(f, frame::CAP).unwrap().messages());
    let said = read.filter_map(|m| match wire::raft::read(m.verb, m.flags, m.body, u64::MAX) {
        Ok(wire::raft::Raft::Appended(a)) if !a.refused => Some((a.head.group.group, a.index)),
        _ => None,
    });
    said.collect()
}

/// The term of the entry at `index` of `group`, as the log `rows` holds it.
fn held(rows: &[Row], group: tape::Group, index: u64) -> Option<u64> {
    rows.iter().filter(|r| r.group == group).fold(None, |had, r| match r.body {
        RowBody::Entry { index: i, term, .. } | RowBody::Member { index: i, term, .. } if i == index => Some(term),
        RowBody::Entry { index: i, .. } | RowBody::Member { index: i, .. } | RowBody::Cut { from: i } if i <= index => {
            None
        }
        _ => had,
    })
}

/// Wherever in the log a copy stands, rows its leader saved of an entry it
/// lacks replace it, and it is then the copy they were saved of: its next save
/// is the same bytes past its own part. It answers from there. Who read it
/// here is given the rows again: a client asks, and the main thread is told
/// each that changed. Rows of an entry its log holds bring it nothing, and it
/// answers at once: it may have said it holds the entries after
/// (`raft-snapshot.9`).
#[test]
fn n_fill_a_copy_is_replaced_by_the_rows_its_leader_saved() {
    let (x, rows) = founded();
    let none = BTreeMap::new();
    let mut leader = life(x, &rows, &none);
    let whole = [0, 1].map(|g| save(&mut leader, x, g).expect("nothing waits"));
    let (mut taken, mut dropped, mut told) = (0, 0, 0);
    for k in 0..=rows.len() {
        for g in 0..2u16 {
            let (key, file) = ((x, g), &whole[usize::from(g)]);
            let at = format!("the first {k} lines, group {g}");
            let mut t = life(x, &rows[..k], &none);
            let _ = opened(&mut t);
            t.take(1 << 20);
            t.client(1);
            t.frame(1, &framed(&sub_msg(7, x, wire::flow::WHOLE, wire::flow::STATE, g, &[], None), 1));
            let (index, before) = (wire::snapshot::head(&file.bytes).unwrap().0.index, t.view(key));
            t.by_peer(0, &came(key, file, 9));
            let group = tape::Group { resource: x, group: g };
            let answered = |t: &T| answers(t).contains(&(g, index));
            let hard = match t.out.fills[..] {
                [Fill::Drop { group: of }] => {
                    assert_eq!(of, group, "{at}");
                    assert!(before.commit >= index || t.view(key).commit == index, "{at}: it holds those rows");
                    t.durable();
                    assert!(answered(&t) || before.commit > index, "{at}: {:?}", t.out.frames);
                    dropped += 1;
                    continue;
                }
                [Fill::Take { group: of, index: its, hard }] => {
                    assert_eq!((of, its), (group, index), "{at}");
                    hard
                }
                ref other => panic!("{at}: {other:?}"),
            };
            let of = wire::snapshot::head(&file.bytes).unwrap().0.term;
            assert!(before.commit < index && held(&rows[..k], group, index) != Some(of), "{at}: {before:?}");
            assert_eq!(ends(&t, 1), [], "{at}: the old rows stand");
            assert_eq!(t.out.restores[0].applied[usize::from(g)], before.applied, "{at}");
            let mark = rows[..k].last().map_or(0, |r| r.chain);
            let (mut sent, mut ended) = (false, Vec::new());
            saves::take(x, &rows[..k], &BTreeMap::from([(key, own(file, hard, mark))]), |i| {
                t.step(i);
                sent |= answered(&t);
                ended.extend(ends(&t, 1));
            });
            assert_eq!(ended, [(7, RETRY, None)], "{at}: who read them asks again");
            t.durable();
            assert!(sent || answered(&t), "{at}: its answer");
            let v = t.view(key);
            assert_eq!((v.commit, v.applied, v.term), (index, index, 9), "{at}");
            let notices = items(&t.take(1 << 20)).iter().filter(|i| i.0 == wire::line::item::NOTICES).count();
            told += notices;
            let again = save(&mut t, x, g).unwrap_or_else(|| panic!("{at}: it waits"));
            let rest = usize::try_from(OWN).unwrap();
            assert!(again.bytes[rest..] == file.bytes[rest..], "{at}: its save");
            taken += 1;
            t.done();
        }
    }
    assert!(taken > 10 && dropped > 5 && told > 5, "{taken} taken, {dropped} dropped, {told} told");
}

/// A copy whose log begins at its own saved rows is not replaced by older
/// ones, of an entry its log no longer holds: its commit alone says that it
/// has them (`raft-snapshot.7`).
#[test]
fn n_fill_rows_older_than_the_copys_own_bring_it_nothing() {
    let (x, rows) = founded();
    let none = BTreeMap::new();
    let saved = |rows: &[Row]| save(&mut life(x, rows, &none), x, 0).expect("nothing waits");
    let (old, new) = (saved(&rows[..rows.len() / 2]), saved(&rows));
    let index = |f: &File| wire::snapshot::head(&f.bytes).unwrap().0.index;
    assert!(0 < index(&old) && index(&old) < index(&new));
    let mut t = life(x, &[], &BTreeMap::from([((x, 0), own(&new, (9, 0), 0))]));
    let before = t.view((x, 0));
    assert_eq!(before.commit, index(&new));
    t.by_peer(0, &came((x, 0), &old, 9));
    assert_eq!(t.out.fills, [Fill::Drop { group: tape::Group { resource: x, group: 0 } }]);
    assert_eq!((t.out.restores.len(), t.view((x, 0)).commit), (0, before.commit));
}

/// Their bites, each with its rule off.
#[test]
#[cfg(feature = "switch")]
fn n_fill_off_bites() {
    bites("raft-snapshot.7", "nodes::fill::n_fill_rows_older_than_the_copys_own_bring_it_nothing");
    bites("raft-snapshot.9", "nodes::fill::n_fill_a_copy_is_replaced_by_the_rows_its_leader_saved");
}

/// The rows of a table's two groups come one after the other, and the second
/// restore, of both, ends the first copy before its answer went out. It
/// answers again, or its leader would wait for that for ever.
#[test]
fn n_fill_a_copy_replaced_with_its_tables_other_answers_still() {
    let (x, rows) = founded();
    let none = BTreeMap::new();
    let mut leader = life(x, &rows, &none);
    let whole = [0, 1].map(|g| save(&mut leader, x, g).expect("nothing waits"));
    let mut t = life(x, &[], &none);
    let (mut disk, mut said) = (BTreeMap::new(), Vec::new());
    for (g, file) in (0..).zip(&whole) {
        t.by_peer(0, &came((x, g), file, 9));
        let [Fill::Take { hard, .. }] = t.out.fills[..] else { panic!("{:?}", t.out.fills) };
        disk.insert((x, g), own(file, hard, 0));
        let applied = t.out.restores[0].applied;
        saves::again(x, applied, &[], &disk, |i| {
            t.step(i);
            said.extend(answers(&t));
        });
    }
    assert_eq!(said, [], "nothing is flushed");
    t.durable();
    said.extend(answers(&t));
    said.sort_unstable();
    assert_eq!(said, [0, 1].map(|g| (g, wire::snapshot::head(&whole[usize::from(g)].bytes).unwrap().0.index)));
}

/// The table of a copy replaced is lost and taken again before its answer
/// went, at any step of the restore: it answers once it stands again.
#[test]
fn n_fill_a_replaced_copy_lost_before_it_answered_answers_still() {
    let (x, rows) = founded();
    let none = BTreeMap::new();
    let file = save(&mut life(x, &rows, &none), x, 0).expect("nothing waits");
    let index = wire::snapshot::head(&file.bytes).unwrap().0.index;
    // The restore's runs and its piece, then none of them.
    for at in 0..=4 {
        let mut t = life(x, &[], &none);
        t.by_peer(0, &came((x, 0), &file, 9));
        let [Fill::Take { hard, .. }] = t.out.fills[..] else { panic!("{:?}", t.out.fills) };
        let disk = BTreeMap::from([((x, 0), own(&file, hard, 0))]);
        let (mut steps, mut said, mut asked) = (0, Vec::new(), Vec::new());
        let mut lose = |t: &mut T| {
            t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: "" }));
            t.step(NodeIn::Store { resource: 1, form: KEEP, id: x });
            asked.push(t.out.restores[0].applied);
        };
        saves::take(x, &[], &disk, |i| {
            if steps == at {
                lose(&mut t);
            }
            steps += 1;
            t.step(i);
            said.extend(answers(&t));
        });
        if steps == at {
            lose(&mut t);
        }
        saves::again(x, asked[0], &[], &disk, |i| {
            t.step(i);
            said.extend(answers(&t));
        });
        t.durable();
        said.extend(answers(&t));
        assert!(steps == 4 && said == [(0, index)], "lost before step {at} of {steps}: {said:?}, not {index}");
    }
}

/// A copy's rows come in runs, and a take may fall between two, as when the
/// app listens there: the main thread is told of none of them until they are
/// all here, or its rows would be of no commit.
#[test]
fn n_fill_a_take_in_a_load_tells_none_of_it() {
    let (x, rows) = founded();
    let none = BTreeMap::new();
    let mut leader = life(x, &rows, &none);
    let whole = [0, 1].map(|g| save(&mut leader, x, g).expect("nothing waits"));
    let rows_told = |i: &&(u8, Vec<u8>)| [wire::line::item::NOTICES, wire::line::item::AGAIN].contains(&i.0);
    let notices = |t: &mut T| items(&t.take(1 << 20)).iter().filter(rows_told).count();
    let (mut before, mut told) = (0, 0);
    for k in 0..rows.len() {
        let mut t = life(x, &rows[..k], &none);
        let _ = opened(&mut t);
        t.by_peer(0, &came((x, 0), &whole[0], 9));
        let [Fill::Take { hard, .. }] = t.out.fills[..] else { continue };
        let disk = BTreeMap::from([((x, 0), own(&whole[0], hard, rows[..k].last().map_or(0, |r| r.chain)))]);
        saves::take(x, &rows[..k], &disk, |i| {
            let in_it = matches!(i, NodeIn::Load { part, .. } if part != TABLES);
            t.step(i);
            if in_it {
                t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: true, fields: &[0] }));
                before += notices(&mut t);
            }
        });
        told += notices(&mut t);
    }
    assert!(before == 0 && told > 5, "{before} in a load, {told} after");
}

/// Where `io` could not keep the rows taken, the restore finds what the disk
/// had before: the copy stands again where it stood, and answers nothing.
#[test]
fn n_fill_rows_not_kept_leave_the_copy_as_it_stood() {
    let (x, rows) = founded();
    let none = BTreeMap::new();
    let mut leader = life(x, &rows, &none);
    let file = save(&mut leader, x, 1).expect("nothing waits");
    let old = &rows[..rows.len() / 2];
    let mut t = life(x, old, &none);
    let before = t.view((x, 1));
    t.by_peer(0, &came((x, 1), &file, 9));
    assert!(matches!(t.out.fills[..], [Fill::Take { .. }]), "{:?}", t.out.fills);
    let mut sent = 0;
    saves::take(x, old, &none, |i| {
        t.step(i);
        sent += t.out.frames.len();
    });
    t.durable();
    assert_eq!((t.view((x, 1)), sent + t.out.frames.len()), (before, 0));
}

/// Rows of a leader of an older term, and those of a table not open here,
/// are dropped, and nothing is answered.
#[test]
fn n_fill_rows_no_copy_here_waits_for_are_dropped() {
    let (x, rows) = founded();
    let none = BTreeMap::new();
    let mut leader = life(x, &rows, &none);
    let file = save(&mut leader, x, 0).expect("nothing waits");
    let mut t = life(x, &rows[..rows.len() / 2], &none);
    t.by_peer(0, &came((x, 0), &file, 0));
    assert_eq!(t.out.fills, [Fill::Drop { group: tape::Group { resource: x, group: 0 } }]);
    assert!(t.out.frames.is_empty() && t.out.restores.is_empty());
    let other = ([3; 16], 1);
    t.by_peer(0, &came(other, &file, 9));
    assert_eq!(t.out.fills, [Fill::Drop { group: tape::Group { resource: other.0, group: 1 } }]);
    // A chunk of rows is `io`'s: one that reaches Node ends the link.
    let mut m = Vec::new();
    let chunk = Snapshot::Chunk { first: None, last: false, place: 5, bytes: &[1] };
    put(&mut m, &Message { head: peers::head((x, 0), LEADER, ME, 9), verb: Verb::Snapshot(chunk) }).unwrap();
    assert!(!t.frame(peers::LINK, &framed(&m, 1)).is_empty(), "the link ends");
}
