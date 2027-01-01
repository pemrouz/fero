//! Lapses of `#sessions` (spec/SHELL.md 2.15; `client-sessions.5`): the
//! entries kept for one, those a save holds, and the writes that wait for an
//! app's check.

use alloc::collections::BTreeMap;

use wire::code::BAD_SHAPE;
use wire::line::{item, WORD_VERB};
use wire::step::{put_word, Word};

use super::*;
use crate::common::saves;

/// A field write to `#sessions`' row `row`, ask `ask`, number 1 in
/// `stream`: its check reads the row's value at the log end.
fn field_write(ask: u64, row: &str, stream: u64) -> Vec<u8> {
    let head = AskHead {
        ask,
        kind: AskKind::Write,
        resource: id(SESSIONS),
        check: None,
        stream,
        number: 1,
        floor: 0,
        copy: 0,
        call_id: 1,
        time_left: 1000,
        before: 0,
        stage: 0,
        path: NO_PATH,
        count: 1,
    };
    let mut m = Vec::new();
    let at = begin_ask(&mut m, &head);
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(1));
    put_ask_write(&mut m, Type::Update, &[Step::Text(row)], &[Step::Text("f")], None, Some(&v), Guard::None);
    end_message(&mut m, at, 0).unwrap();
    m
}

/// A judge reads the batches of the entries kept for a lapse (DESIGN 2.5;
/// spec/SHELL.md 2.6, "The log in memory"): Raft counts them as applied and
/// every voter holds them, so a tick's floor passes them, and still the
/// value at the log end is in them alone. A field write to a row a kept
/// entry set is judged, and answered at its commit.
#[test]
fn a_judge_reads_the_entries_kept_for_a_lapse() {
    let mut w = lapse_world();
    let s = session(0, 1);
    lapse_proposed(&mut w, s);
    w.ts[1].commit(SESSIONS, 0);
    let held = w.carry();
    // A second lease row, its entry kept behind the lapse's.
    let other = session(0, s + 1);
    let row = lease(other);
    w.ts[1].send(LINK, &write(1, SESSIONS, &[&row], other, 1));
    w.ts[1].commit(SESSIONS, 0);
    assert_eq!(w.ts[1].said(), [(LINK, 1, DONE)]);
    // The third voter holds the whole log too, and a tick looks at the floor.
    let key = key_of(SESSIONS, 0);
    let (last, term) = w.ts[1].peers.last(key);
    let (from, me) = (w.ts[1].peers.id(2), w.ts[1].peers.me_id());
    w.ts[1].by_peer(2, &peers::appended(key, (from, me, term), last, Kind::Entries, None));
    w.ts[1].tick(3 + SESSION_MS);
    w.ts[1].send(LINK, &field_write(2, &row, other + 1));
    w.ts[1].hand(&held[0]);
    w.ts[1].commit(SESSIONS, 0);
    assert_eq!(w.ts[1].said(), [(LINK, 2, BAD_SHAPE)], "a field of an int");
    for t in &w.ts {
        t.done();
    }
}

/// The same judge reads the batches sealed after the entries kept, which
/// wait for their commit in Raft's log alone: with an entry kept, a field
/// write to a row a later batch set is judged, and answered at its commit.
#[test]
fn a_judge_reads_the_batches_after_the_entries_kept_for_a_lapse() {
    let mut w = lapse_world();
    let s = session(0, 1);
    lapse_proposed(&mut w, s);
    w.ts[1].commit(SESSIONS, 0);
    let held = w.carry();
    let other = session(0, s + 1);
    let row = lease(other);
    w.ts[1].send(LINK, &write(1, SESSIONS, &[&row], other, 1));
    w.ts[1].send(LINK, &field_write(2, &row, other + 1));
    w.ts[1].hand(&held[0]);
    w.ts[1].commit(SESSIONS, 0);
    assert_eq!(w.ts[1].said(), [(LINK, 1, DONE), (LINK, 2, BAD_SHAPE)], "a field of an int");
    for t in &w.ts {
        t.done();
    }
}

/// A write that waits for the app's own check when its session's lapse comes
/// is held as one that comes then: its check's word lands nothing, no other
/// look goes up, and it is told `lapsed` after form 7 (spec/RULES.md 3).
#[test]
fn a_checked_write_of_a_session_whose_lapse_comes_is_held() {
    let mut w = lapse_world();
    let s = session(0, 1);
    let mut options = Vec::new();
    put_value(
        &mut options,
        &Value::Object(vec![("rows".into(), Value::Text("grouped".into())), ("check".into(), Value::Bool(true))]),
    );
    let (p, t) = (part(1), &mut w.ts[3]);
    t.form(&Hand::Open { resource: 7, group: 1, id: id(ITEMS), founds: false, name: ITEMS, options: &options });
    t.gain(ITEMS, 1);
    t.send(LINK, &write(1, ITEMS, &[&p, "r"], s, 1));
    assert!(!kinds(&t.gather().0).contains(&item::CHECK), "a look waits until its resource's kind 10 has gone");
    t.form(&Hand::Gone { resource: 7 });
    assert_eq!(kinds(&t.gather().0).iter().filter(|k| **k == item::CHECK).count(), 1);
    lapse_proposed(&mut w, s);
    w.ts[1].commit(SESSIONS, 0);
    let held = w.carry();
    let mut word = Vec::new();
    let slot = wire::slot::slot_of(p.as_bytes(), 4095);
    put_word(&mut word, &Word { resource: 7, slot, look: 1, taken: 1, refused: None });
    let mut hand = vec![0, 0, 0, 0, WORD_VERB, 0];
    hand.extend_from_slice(&u32::try_from(word.len()).unwrap().to_le_bytes());
    hand.extend(word);
    w.ts[3].step(NodeIn::Line(LineCall::HandIn(&hand)));
    assert_eq!(w.ts[3].proposed(ITEMS, 1), 0, "nothing of the session lands before the lapse applies");
    assert!(!kinds(&w.ts[3].gather().0).contains(&item::CHECK), "nor is it looked at");
    w.ts[1].hand(&held[0]);
    w.carry();
    w.ts[3].commit(ITEMS, 1);
    assert_eq!(w.ts[3].said(), [(LINK, 1, LAPSED)]);
    w.done();
}

/// A life of `#sessions`' thread begun at a save (spec/HEAL.md 2.10): the
/// session its log had lapsed goes to the other threads in the two phases
/// an entry's does. Until each holds its attempts the group is not ready,
/// and an entry logged after the save waits, and so a save begun after it;
/// then form 7 goes out, and an attempt held is told `lapsed`.
#[test]
fn a_save_of_sessions_loaded_lapses_its_sessions_in_two_phases() {
    let mut w = lapse_world();
    let (s, later) = (session(0, 1), session(0, session(0, 1) + 1));
    lapse_proposed(&mut w, s);
    w.ts[1].commit(SESSIONS, 0);
    for held in w.carry() {
        w.ts[1].hand(&held);
    }
    let group = tape::Group { resource: id(SESSIONS), group: 0 };
    let save = |t: &mut T| {
        saves::save(group, |i| {
            t.step(i);
            t.out.save.take().expect("a save's step answers")
        })
    };
    let old = &mut w.ts[1];
    old.durable();
    let mark = old.peers.last_chain();
    let whole = saves::File { mark, ..save(old).expect("nothing waits") };
    let at = old.view(key_of(SESSIONS, 0)).commit;
    old.send(LINK, &write(9, SESSIONS, &[&lease(later)], later, 1));
    old.commit(SESSIONS, 0);
    old.durable();
    let journal: Vec<kernel::Row> = old.peers.journal.values().cloned().collect();
    // The next life: its open, the save, the entry after it.
    let mut t = T::with(1, kernel::Dials { held: true, ..peers::DIALS });
    t.open(SESSIONS_NO, 0, SESSIONS);
    let whole = BTreeMap::from([((group.resource, 0), whole)]);
    saves::take(group.resource, &journal, &whole, |i| t.step(i));
    // The forms of a lapse, not the leaders' (form 1).
    let forms = |t: &mut T| t.handed().into_iter().map(|h| h.1).filter(|b| b[0] != 1).collect::<Vec<_>>();
    let applied = |t: &T| t.node.group(SESSIONS_NO, 0).unwrap().0.applied();
    let mut list = Vec::new();
    put_sessions(&mut list, &[s]);
    let coming = bytes(&Hand::Coming { resource: SESSIONS_NO, sessions: &list });
    assert_eq!(forms(&mut t), [coming], "form 2 of the save's session");
    assert_eq!(applied(&t), at, "the entry after the save waits");
    assert!(save(&mut t).is_none(), "and so does a save");
    // Group 1's half, for which the open waits too.
    t.form(&Hand::Half { resource: SESSIONS_NO, first: 2048, len: 2048, group: 1, leader: 0, rows: 0 });
    assert!(!kinds(&t.gather().0).contains(&OPENED), "and the open");
    // Form 3 of another session changes nothing, its own lets both go.
    let mut other = Vec::new();
    put_sessions(&mut other, &[later]);
    t.form(&Hand::Held { resource: SESSIONS_NO, sessions: &other });
    assert_eq!((applied(&t), forms(&mut t).len()), (at, 0));
    t.form(&Hand::Held { resource: SESSIONS_NO, sessions: &list });
    let done = bytes(&Hand::Applied { resource: SESSIONS_NO, sessions: &list, applied: true });
    assert_eq!(forms(&mut t), [done], "form 7 in that step");
    assert_eq!(applied(&t), at + 1);
    assert!(kinds(&t.gather().0).contains(&OPENED), "ready");
    assert_eq!(save(&mut t), save(&mut w.ts[1]), "as the life before stands");
    t.done();
}
