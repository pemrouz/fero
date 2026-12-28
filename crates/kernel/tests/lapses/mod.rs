//! Lapses of `#sessions` (spec/SHELL.md 2.15; `client-sessions.5`): the
//! entries kept for one.

use wire::code::BAD_SHAPE;

use super::*;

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
