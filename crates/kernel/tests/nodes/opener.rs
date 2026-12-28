//! N-opener: an open's opener through Node under `one` (spec/HEAL.md
//! 2.3, "Wired in Node and `io`"): each store ask Node makes, each answer
//! (tape kind 5) it steps, one lost, and a restart at each step, by what
//! the dir and the journal held at boot (`NodeOpts.ids`).
//!
//! - O1: a name the dir does not hold: write, create, found; the home
//!   copy proposes the first entry, its records system records, before
//!   any write; once it applies, keep; once kept, the open answers.
//! - O2: the store names another id: keep it, open with it, the home
//!   copy taking no voters until its log holds a batch, then taking them.
//! - O3: a lost answer: nothing is asked again, the open waits; an answer
//!   of another form, id or number changes nothing.
//! - O4: a restart after each step, by what the dir and journal held.
//! - O5: the bytes are the life's seed mixed with the open's number.
//! - O6: a reopen in the life opens with the id kept, asking nothing.
//! - O7: a close of an open that waits drops its opener.
//! - O8: the first entry reaches no reader: `flow` sees none of it.

use super::*;

use kernel::found::{Dir, Held};
use kernel::opens::{StoreAsk, CREATE, KEEP, WRITE};
use wire::record::{Body, KIND_SYSTEM};

/// A Node whose dir held `ids` at boot, its seed `seed`.
fn booted(ids: &[kernel::Known<'_>], seed: [u8; 16]) -> T {
    T::made(&NodeOpts { ids, seed, ..OPTS })
}

/// The store asks since the row last looked, each its number, form and id.
fn asks(t: &mut T) -> Vec<(u64, u8, [u8; 16])> {
    let asks: Vec<StoreAsk> = core::mem::take(&mut t.stores);
    asks.iter()
        .map(|a| {
            assert_eq!(a.name, NAME, "an ask names its open's name");
            (a.resource, a.form, a.id)
        })
        .collect()
}

/// The store's answer to open `number`'s ask of `form`, naming `id`.
fn answer(t: &mut T, number: u64, form: u8, id: [u8; 16]) {
    t.step(NodeIn::Store { resource: number, form, id });
}

/// Whether a take holds open `number`'s kind 10 (the open answers).
fn answered(t: &mut T) -> bool {
    let took = t.take(1 << 16);
    items(&took).iter().any(|i| i.0 == wire::line::item::OPENED)
}

/// The system records of the first batch group 0 of `id` logged, and how
/// many records it holds.
fn first_batch(t: &T, id: [u8; 16]) -> Option<(usize, usize)> {
    let b = t.peers.journal.values().find_map(|r| match &r.body {
        RowBody::Entry { batch, .. } if r.group.resource == id && r.group.group == 0 && !batch.is_empty() => {
            Some(batch.clone())
        }
        _ => None,
    })?;
    let read = wire::batch::read(&b, &mut Keys::new()).expect("a logged batch reads");
    let all = read.records().count();
    let system = read.records().filter(|r| matches!(r.body, Body::Skipped { kind: KIND_SYSTEM })).count();
    Some((system, all))
}

/// The voters of open `number`'s group `g`, as its log's config holds
/// them, rising.
fn voters(t: &T, number: u64, g: u16) -> Vec<u64> {
    let mut v = t.node.stored_voters(number, g).expect("the group is held");
    v.sort_unstable();
    v
}

/// O1: write, create, found; the first entry, of system records alone,
/// is the home log's first batch; then keep; then the open answers.
#[test]
fn o1_a_name_not_held_is_founded_through_the_store_then_kept_then_opened() {
    let mut t = booted(&[], [7; 16]);
    let n = t.open(NAME);
    assert_eq!(n, 1, "call 8 gives its number at once");
    let [(1, WRITE, c)] = asks(&mut t)[..] else { panic!("the first ask writes a candidate") };
    assert_ne!(c, [0; 16]);
    assert_eq!(t.node.id(n), None, "nothing opens before the id is held");
    answer(&mut t, n, WRITE, c);
    assert_eq!(asks(&mut t), [(n, CREATE, c)], "once written, the store is asked");
    answer(&mut t, n, CREATE, c);
    assert_eq!(asks(&mut t), [], "its own candidate: it founds");
    assert_eq!(t.node.id(n), Some(c), "the resource opens with the candidate");
    assert!(!answered(&mut t), "the open waits for the id kept");
    assert_eq!(voters(&t, n, 0), [10, 20, 30], "the founder's home copy takes the hosts' voters");
    t.elect((c, 0), 1);
    let (system, all) = first_batch(&t, c).expect("the leader proposes the first entry");
    assert!(system > 0 && system == all, "the first entry holds system records alone: {system} of {all}");
    assert_eq!(asks(&mut t), [(n, KEEP, c)], "once the first entry applies, it asks to keep");
    assert!(!answered(&mut t), "the open waits for the keep");
    answer(&mut t, n, KEEP, c);
    assert!(answered(&mut t), "once kept, the open answers");
    t.done();
}

/// O2: the store names another server's id: kept, opened with, its home
/// copy gated until its log holds a batch, the founder's first entry.
#[test]
fn o2_an_id_the_store_names_is_kept_and_its_home_copy_votes_only_once_its_log_holds_a_batch() {
    // The founder, on another seed: its first entry is the batch fed.
    let mut f = booted(&[], [8; 16]);
    let n = f.open(NAME);
    let [(_, WRITE, x)] = asks(&mut f)[..] else { panic!("the founder writes") };
    answer(&mut f, n, WRITE, x);
    answer(&mut f, n, CREATE, x);
    f.elect((x, 0), 1);
    let first = f.peers.journal.values().find_map(|r| match &r.body {
        RowBody::Entry { batch, .. } if r.group.resource == x && !batch.is_empty() => Some(batch.clone()),
        _ => None,
    });
    let first = first.expect("the founder proposed its first entry");

    let mut t = booted(&[], [7; 16]);
    assert_eq!(t.open(NAME), n);
    let [(_, WRITE, c)] = asks(&mut t)[..] else { panic!("it writes") };
    assert_ne!(c, x, "two seeds draw two candidates");
    answer(&mut t, n, WRITE, c);
    assert_eq!(asks(&mut t), [(n, CREATE, c)]);
    answer(&mut t, n, CREATE, x);
    assert_eq!(asks(&mut t), [(n, KEEP, x)], "another id: it keeps the stored one");
    assert_eq!(t.node.id(n), None);
    answer(&mut t, n, KEEP, x);
    assert_eq!(t.node.id(n), Some(x), "it opens with the stored id");
    assert!(answered(&mut t), "and the open answers: it founds nothing");
    assert_eq!(voters(&t, n, 0), Vec::<u64>::new(), "its home copy takes no voters");
    assert_eq!(voters(&t, n, 1), [10, 20, 30], "group 1 takes them at once");
    // The founder leads in term 1: its empty entry, then the first entry.
    t.heartbeat((x, 0), 1, 1);
    t.feed((x, 0), 1, &[&[], &first], true);
    assert_eq!(voters(&t, n, 0), [10, 20, 30], "its log holds the first entry: it takes them");
    t.done();
}

/// O3: a lost answer asks nothing again, however long; an answer of
/// another form, id or number changes nothing; a second call 8 of the
/// name waits on the first.
#[test]
fn o3_a_lost_answer_leaves_the_open_waiting_and_a_wrong_answer_changes_nothing() {
    let mut t = booted(&[], [7; 16]);
    let n = t.open(NAME);
    let [(_, WRITE, c)] = asks(&mut t)[..] else { panic!("it writes") };
    t.tick(60_000);
    assert_eq!(asks(&mut t), [], "no opener ticks: nothing is asked again");
    assert_eq!(t.open(NAME), n, "a second open waits on the first");
    assert_eq!(asks(&mut t), []);
    let other = [0x5a; 16];
    answer(&mut t, n, WRITE, other);
    answer(&mut t, n, CREATE, c);
    answer(&mut t, n, KEEP, c);
    answer(&mut t, n + 1, WRITE, c);
    assert_eq!(asks(&mut t), [], "another id, form or number changes nothing");
    assert_eq!(t.node.id(n), None);
    answer(&mut t, n, WRITE, c);
    assert_eq!(asks(&mut t), [(n, CREATE, c)], "the right answer goes on");
    assert!(!answered(&mut t));
    t.done();
}

/// O4: a later life, by what the dir and journal held: nothing, so it
/// writes; a candidate with no copy or a copy whose log holds no batch, so
/// it asks the store at once and founds on its own; a candidate whose
/// first entry the journal holds, so it keeps it and opens, founding
/// nothing, its home copy voting; the id, so it opens at once.
#[test]
fn o4_a_restart_after_each_step_goes_on_from_what_the_dir_and_journal_hold() {
    let c = [0x11; 16];
    let known = |dir, home| [kernel::Known { name: NAME, dir, home }];
    // Before the write's answer: the dir holds nothing.
    let mut t = booted(&known(Dir::Nothing, Held::Nothing), [7; 16]);
    let n = t.open(NAME);
    assert!(matches!(asks(&mut t)[..], [(_, WRITE, _)]), "nothing held: it writes");
    // Written, before the store's answer or the first entry's flush.
    for home in [Held::Nothing, Held::Copy] {
        let mut t = booted(&known(Dir::Candidate(c), home), [7; 16]);
        assert_eq!(t.open(NAME), n);
        assert_eq!(asks(&mut t), [(n, CREATE, c)], "a candidate, {home:?}: the store at once");
        answer(&mut t, n, CREATE, c);
        assert_eq!(t.node.id(n), Some(c), "its own: it founds");
        t.elect((c, 0), 1);
        assert_eq!(asks(&mut t), [(n, KEEP, c)], "and keeps once the first entry applies");
    }
    // Founded, before the keep's answer.
    let mut t = booted(&known(Dir::Candidate(c), Held::First), [7; 16]);
    assert_eq!(t.open(NAME), n);
    assert_eq!(asks(&mut t), [(n, KEEP, c)], "the first entry held: it keeps");
    answer(&mut t, n, KEEP, c);
    assert_eq!(t.node.id(n), Some(c));
    assert!(answered(&mut t), "it founds nothing: the open answers");
    assert_eq!(voters(&t, n, 0), [10, 20, 30], "the journal holds its first entry: its home copy votes");
    // Kept.
    let mut t = booted(&known(Dir::Id(c), Held::First), [7; 16]);
    assert_eq!(t.open(NAME), n);
    assert_eq!(asks(&mut t), [], "the id held: it opens at once");
    assert_eq!(t.node.id(n), Some(c));
    assert!(answered(&mut t));
    t.done();
}

/// O5: the 16 bytes are the life's seed mixed with the open's number: one
/// seed draws alike in two Nodes, two numbers or two seeds draw apart.
#[test]
fn o5_a_candidate_is_drawn_from_the_seed_and_the_open_s_number() {
    let first = |seed: [u8; 16], names: &[&str]| {
        let mut t = booted(&[], seed);
        let mut drawn = Vec::new();
        for name in names {
            t.step(NodeIn::Line(LineCall::Open { name, options: &[8, 0] }));
            drawn.extend(core::mem::take(&mut t.stores).into_iter().map(|a| a.id));
        }
        drawn
    };
    let a = first([7; 16], &[NAME, "other"]);
    assert_eq!(a, first([7; 16], &[NAME, "other"]), "a tape replays them");
    assert_ne!(a[0], a[1], "two numbers draw apart");
    assert_ne!(a[0], first([8; 16], &[NAME])[0], "two seeds draw apart");
}

/// O6: the id an open kept is held for the rest of the life: closed and
/// opened again, the name opens with it at once and asks the store
/// nothing; it answers once the journal restores its copies.
#[test]
fn o6_a_reopen_in_the_life_opens_with_the_id_kept_and_asks_nothing() {
    let mut t = booted(&[], [7; 16]);
    let n = t.open(NAME);
    let [(_, WRITE, c)] = asks(&mut t)[..] else { panic!("it writes") };
    answer(&mut t, n, WRITE, c);
    assert_eq!(asks(&mut t), [(n, CREATE, c)]);
    answer(&mut t, n, CREATE, c);
    t.elect((c, 0), 1);
    assert_eq!(asks(&mut t), [(n, KEEP, c)]);
    answer(&mut t, n, KEEP, c);
    assert!(answered(&mut t), "the open answers once kept");
    t.step(NodeIn::Line(LineCall::Close { resource: n }));
    assert_eq!(t.node.id(n), None, "closed");
    let again = t.open(NAME);
    assert_eq!(asks(&mut t), [], "the id is held: no ask");
    assert_eq!(t.node.id(again), Some(c), "it opens with the id kept, at once");
    assert_eq!(t.out.restores.len(), 1, "its copies wait for the journal (SHELL 2.6)");
    t.restore();
    assert!(answered(&mut t), "and answers");
    t.done();
}

/// O7: a close of an open that waits for its id drops its opener: its
/// late answer opens nothing and asks nothing, and the name's next open is
/// a new one, with an opener of its own.
#[test]
fn o7_a_close_of_an_open_that_waits_drops_its_opener() {
    let mut t = booted(&[], [7; 16]);
    let n = t.open(NAME);
    let [(_, WRITE, c)] = asks(&mut t)[..] else { panic!("it writes") };
    t.step(NodeIn::Line(LineCall::Close { resource: n }));
    answer(&mut t, n, WRITE, c);
    assert_eq!(asks(&mut t), [], "the late answer asks nothing");
    assert_eq!(t.node.id(n), None, "and opens nothing");
    let again = t.open(NAME);
    assert_eq!(again, n + 1, "a new open");
    let [(m, WRITE, d)] = asks(&mut t)[..] else { panic!("its own opener writes") };
    assert_eq!(m, again);
    assert_ne!(d, c, "drawn with its own number");
    t.done();
}

/// O8: the first entry, system records alone, reaches no reader of the
/// log: `flow` sees none of it (HEAL 2.3, "The apply"), so a reader that
/// subscribed before it applied is handed no batch.
#[test]
fn o8_the_first_entry_reaches_no_reader_of_the_log() {
    let mut t = booted(&[], [7; 16]);
    let n = t.open(NAME);
    let [(_, WRITE, c)] = asks(&mut t)[..] else { panic!("it writes") };
    answer(&mut t, n, WRITE, c);
    answer(&mut t, n, CREATE, c);
    t.call3(&subs::sub_msg(3, c, wire::flow::WHOLE, wire::flow::LOG, 0, &[], None));
    t.elect((c, 0), 1);
    assert!(first_batch(&t, c).is_some(), "the first entry applied");
    let batches: Vec<Vec<u8>> =
        items(&t.take(1 << 20)).into_iter().filter(|i| i.0 == wire::line::item::BATCHES).map(|i| i.1).collect();
    assert_eq!(batches, Vec::<Vec<u8>>::new(), "no reader is handed the first entry");
    t.done();
}
