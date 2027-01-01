//! N-opener: an open's opener through Node under `one` (spec/HEAL.md
//! 2.3, "Wired in Node and `io`"): each store ask Node makes, each answer
//! (tape kind 5) it steps, one lost, and a restart at each step, by what
//! the dir and the journal held at boot (`NodeOpts.ids`).
//!
//! - O1: a name the dir does not hold: write, create, found; the home
//!   copy proposes the first entry, its records system records, before
//!   any write; once it applies, keep; once kept, the open answers.
//! - O2: the store names another id: keep it, open with it, the home
//!   copy taking the voters but not standing until its log holds a batch,
//!   nor the open answering until that applies (`resource-shape.1`).
//! - O3: a lost answer: nothing is asked again, the open waits; an answer
//!   of another form, id or number changes nothing.
//! - O4: a restart after each step, by what the dir and journal held.
//! - O5: the bytes are the life's seed mixed with the open's number.
//! - O6: a reopen in the life opens with the id kept, asking nothing.
//! - O7: a close of an open that waits drops its opener.
//! - O8: the founder's home copy, until its first entry applies, sends an
//!   append only once the rows it carries are flushed.
//! - O9: a home copy not founding may not stand while its log holds no
//!   batch, nor until the batch is flushed; then, the founder down for
//!   good, it stands, leads and commits the first entry once.
//! - O10: the founder back without the first entry is refused by the log
//!   rule; the copy that holds it leads and hands it the first entry.
//! - O11: a close after the create was asked, the create landing anyway:
//!   the reopen asks the store with the candidate written and founds on it.
//! - O12: a close after `Found`, before the first entry applies: the
//!   reopen founds on the same candidate, and one first entry lands.
//! - O13: a home copy not founding, restored, stands only once its log
//!   holds a batch: not on the leader's empty entry alone, and on a first
//!   entry restored unapplied.
//! - O14: the founder that loses the lead before its first entry commits
//!   and gains it again proposes no second first entry.
//! - O15: an id adopted from the store whose home copy hears of no
//!   leader for 10 s says once that it waits for a holder (kind 15); one
//!   that hears a leader first says nothing.
//! - O16: the settings the first entry logs are the open's options but for
//!   its methods and its check, one server's own (spec/METHODS.md pick 15).
//! - O17: an open that waits for a table a live server holds says so each
//!   time `io` names the holder, and sends a client's check there
//!   (spec/DISK.md 2.10).
//! - O18: the candidate the dir held was founded since, and dropped
//!   (spec/DROP.md 4): the open begins again with one of its own.

use super::*;
use wire::tape::Hand;

use crate::common::peers::{append, appended, timeout_now, LINK};
use kernel::found::{Dir, Held};
use kernel::opens::{StoreAsk, CREATE, KEEP, LEAVE, LOOK, WRITE};
use wire::raft::{self as rv, Appended, Voted};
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
pub(super) fn answer(t: &mut T, number: u64, form: u8, id: [u8; 16]) {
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

/// A founder on seed `seed`: its open's number and its candidate, which
/// the store holds, so its home copy founds.
fn founder(seed: [u8; 16]) -> (T, u64, [u8; 16]) {
    founder_of(seed, IN_GROUPS)
}

/// As [`founder`], its open's options `options`.
pub(super) fn founder_of(seed: [u8; 16], options: &[u8]) -> (T, u64, [u8; 16]) {
    let mut f = booted(&[], seed);
    let n = f.open_as(NAME, options);
    let [(_, WRITE, x)] = asks(&mut f)[..] else { panic!("the founder writes") };
    answer(&mut f, n, WRITE, x);
    answer(&mut f, n, CREATE, x);
    assert_eq!(asks(&mut f), [(n, CREATE, x)], "its own candidate: it founds");
    (f, n, x)
}

/// The first entry a founder on another seed proposes, and its id.
fn first_entry() -> ([u8; 16], Vec<u8>) {
    first_entry_of(IN_GROUPS)
}

/// As [`first_entry`], the founder's open's options `options`.
pub(super) fn first_entry_of(options: &[u8]) -> ([u8; 16], Vec<u8>) {
    let (mut f, _, x) = founder_of([8; 16], options);
    f.elect((x, 0), 1);
    let first = f.peers.journal.values().find_map(|r| match &r.body {
        RowBody::Entry { batch, .. } if r.group.resource == x && !batch.is_empty() => Some(batch.clone()),
        _ => None,
    });
    (x, first.expect("the founder proposed its first entry"))
}

/// A Node the store tells of id `x`, kept: its home copy does not found.
/// Its Raft tick is a millisecond, so a row's ticks reach an election.
fn follower(x: [u8; 16]) -> T {
    follower_of(x, IN_GROUPS)
}

/// As [`follower`], its open's options `options`.
pub(super) fn follower_of(x: [u8; 16], options: &[u8]) -> T {
    let consensus = kernel::Dials { tick_ms: 1, ..peers::DIALS };
    let mut t = T::made(&NodeOpts { ids: &[], seed: [7; 16], consensus, ..OPTS });
    let n = t.open_as(NAME, options);
    let [(_, WRITE, c)] = asks(&mut t)[..] else { panic!("it writes") };
    answer(&mut t, n, WRITE, c);
    answer(&mut t, n, CREATE, x);
    answer(&mut t, n, KEEP, x);
    assert_eq!(asks(&mut t), [(n, CREATE, c), (n, KEEP, x)]);
    assert_eq!(t.node.id(n), Some(x), "it opens with the stored id");
    t.tick(0);
    // Server 2's link, so a vote is asked of it too.
    t.up(LINK + 2, Role::Member, OTHER);
    t
}

/// The Raft messages of group `key` the last step sent server `n`, read.
fn told(t: &T, key: ([u8; 16], u16), n: u32, mut each: impl FnMut(&rv::Raft<'_>)) {
    for (_, f) in t.out.frames.iter().filter(|(l, _)| *l == LINK + n) {
        for m in frame::read(f, frame::CAP).unwrap().messages() {
            let Ok(r) = rv::read(m.verb, m.flags, m.body, rv::MOST) else { continue };
            if (r.head().group.resource, r.head().group.group) == key {
                each(&r);
            }
        }
    }
}

/// The `APPEND`s of entries of group `key` the last step sent server `n`:
/// of each, which entries hold a batch.
fn appends(t: &T, key: ([u8; 16], u16), n: u32) -> Vec<Vec<bool>> {
    let mut out = Vec::new();
    told(t, key, n, |r| {
        if let rv::Raft::Append(a) = r {
            if a.fields.kind == Kind::Entries && a.count() > 0 {
                out.push(a.entries().map(|e| e.data.batch().is_some()).collect());
            }
        }
    });
    out
}

/// Whether the last step asked server `n` for a vote of group `key`, a
/// pre-vote or not.
fn asked(t: &T, key: ([u8; 16], u16), n: u32) -> bool {
    let mut asked = false;
    told(t, key, n, |r| asked |= matches!(r, rv::Raft::Vote(_)));
    asked
}

/// The last step's answer to server `n`'s vote of group `key`: whether
/// it granted.
fn granted(t: &T, key: ([u8; 16], u16), n: u32) -> Option<bool> {
    let mut granted = None;
    told(t, key, n, |r| {
        if let rv::Raft::Voted(v) = r {
            granted = Some(!v.refused);
        }
    });
    granted
}

/// The head of server `from`'s message to this server in `term`.
fn head(key: ([u8; 16], u16), from: u64, term: u64) -> rv::Head {
    rv::Head { group: tape::Group { resource: key.0, group: key.1 }, incarnation: 0, from, to: 30, term }
}

/// Server `from`'s grant of this server's vote in `term`, a pre-vote's
/// when `pre`.
fn grant(key: ([u8; 16], u16), from: u64, term: u64, pre: bool) -> Vec<u8> {
    let mut m = Vec::new();
    let head = head(key, from, term);
    rv::put_voted(&mut m, &Voted { head, pre, refused: false }).unwrap();
    m
}

/// Server `from`'s pre-vote in `term`, its log ending at `last` (term,
/// index).
fn pre_vote(key: ([u8; 16], u16), from: u64, term: u64, last: (u64, u64)) -> Vec<u8> {
    let mut m = Vec::new();
    let head = head(key, from, term);
    let v = rv::Vote { head, last_term: last.0, last_index: last.1, pre: true, transfer: false };
    rv::put_vote(&mut m, &v).unwrap();
    m
}

/// Server `from`'s refusal in `term` of an append after `index`, its log
/// ending at `hint` (index, term).
fn refused(key: ([u8; 16], u16), from: u64, term: u64, index: u64, hint: (u64, u64)) -> Vec<u8> {
    let mut m = Vec::new();
    let head = head(key, from, term);
    let a = Appended {
        head,
        index,
        hint_index: hint.0,
        hint_term: hint.1,
        kind: Kind::Entries,
        refused: true,
        context: None,
        unhealthy: false,
    };
    rv::put_appended(&mut m, &a).unwrap();
    m
}

/// Ticks of an election timeout and more, from `ms` on, until the copy of
/// `key` asks server `n` for a vote: whether it asked.
fn stands(t: &mut T, key: ([u8; 16], u16), n: u32, ms: &mut u64) -> bool {
    for _ in 0..4 {
        *ms += 10;
        t.tick(*ms);
        if asked(t, key, n) {
            return true;
        }
    }
    false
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
/// copy taking the voters but not standing until its log holds a batch,
/// the founder's first entry.
#[test]
fn o2_an_id_the_store_names_is_kept_and_its_home_copy_stands_only_once_its_log_holds_a_batch() {
    // The founder, on another seed: its first entry is the batch fed.
    let (x, first) = first_entry();
    let mut t = booted(&[], [7; 16]);
    let n = t.open(NAME);
    let [(_, WRITE, c)] = asks(&mut t)[..] else { panic!("it writes") };
    assert_ne!(c, x, "two seeds draw two candidates");
    answer(&mut t, n, WRITE, c);
    assert_eq!(asks(&mut t), [(n, CREATE, c)]);
    answer(&mut t, n, CREATE, x);
    assert_eq!(asks(&mut t), [(n, KEEP, x)], "another id: it keeps the stored one");
    assert_eq!(t.node.id(n), None);
    answer(&mut t, n, KEEP, x);
    assert_eq!(t.node.id(n), Some(x), "it opens with the stored id");
    assert!(!answered(&mut t), "the open waits for the log's word of its rows");
    assert_eq!(voters(&t, n, 0), [10, 20, 30], "its home copy takes the hosts' voters");
    assert_eq!(voters(&t, n, 1), [10, 20, 30]);
    let key = (x, 0);
    // The founder leads in term 1: a hand-over asks no vote of a copy
    // whose log holds no batch.
    // A vote ask waits for the flush of its term and vote (SHELL 2.6).
    t.heartbeat(key, 1, 1);
    t.by_peer(1, &timeout_now(key, 10, 30, 1));
    t.durable();
    assert!(!asked(&t, key, 1), "its log holds no batch: it may not stand");
    // The founder's empty entry, then the first entry, flushed.
    t.feed(key, 1, &[&[], &first], true);
    assert!(answered(&mut t), "the first entry applied, the open answers");
    t.by_peer(1, &timeout_now(key, 10, 30, 1));
    t.durable();
    assert!(asked(&t, key, 1), "its log holds the first entry, flushed: it stands");
    t.done();
}

/// O3: a lost answer asks nothing again, however long; an answer of
/// another form or number changes nothing; a second call 8 of the name
/// waits on the first; a write answered with another candidate, the
/// take's (spec/DISK.md 2.9), goes on with that one.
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
    answer(&mut t, n, CREATE, c);
    answer(&mut t, n + 1, WRITE, c);
    assert_eq!(asks(&mut t), [], "another form or number changes nothing");
    assert_eq!(t.node.id(n), None);
    answer(&mut t, n, WRITE, other);
    assert_eq!(asks(&mut t), [(n, CREATE, other)], "the take's candidate goes on");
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
            t.step(NodeIn::Line(LineCall::Open { name, options: IN_GROUPS }));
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
    assert_eq!(t.stores[0].group, None, "both groups' in one ask, held on one thread");
    assert_eq!(asks(&mut t), [(n, LEAVE, c)], "the store lets the table go (DISK 2.6)");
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
/// a new one, with an opener of its own, which reads the candidate the
/// write asked for and draws none.
#[test]
fn o7_a_close_of_an_open_that_waits_drops_its_opener() {
    let mut t = booted(&[], [7; 16]);
    let n = t.open(NAME);
    let [(_, WRITE, c)] = asks(&mut t)[..] else { panic!("it writes") };
    t.step(NodeIn::Line(LineCall::Close { resource: n }));
    assert_eq!(asks(&mut t), [(n, LEAVE, [0; 16])], "the store lets go of what its take made (DISK 2.6)");
    answer(&mut t, n, WRITE, c);
    assert_eq!(asks(&mut t), [], "the late answer asks nothing");
    assert_eq!(t.node.id(n), None, "and opens nothing");
    let again = t.open(NAME);
    assert_eq!(again, n + 1, "a new open");
    assert_eq!(asks(&mut t), [(again, CREATE, c)], "its own opener asks the store with the candidate written");
    t.done();
}

/// O8: the founder's home copy, until its first entry applies, sends an
/// append only once the rows it carries are flushed, so no follower holds
/// an entry the founder could lose (HEAL 2.3, "The first entry").
#[test]
fn o8_the_founder_sends_an_append_only_once_the_rows_it_carries_are_flushed() {
    let (mut f, n, x) = founder([7; 16]);
    let key = (x, 0);
    f.by_peer(1, &timeout_now(key, 10, 30, 0));
    f.durable();
    f.by_peer(1, &grant(key, 10, 1, false));
    assert!(f.view(key).leads, "it leads in term 1, and proposes the first entry");
    assert_eq!(appends(&f, key, 1), Vec::<Vec<bool>>::new(), "its empty entry is not flushed: no append goes");
    let at = f.peers.journal.iter().find(|(_, r)| matches!(r.body, RowBody::Entry { index: 2, .. }));
    let at = at.map(|(c, _)| *c).expect("the first entry's row");
    f.peers.marked = at - 1;
    f.step(NodeIn::Durable { chain: at - 1 });
    assert_eq!(appends(&f, key, 1), [vec![false]], "its empty entry's rows flushed, it goes");
    f.by_peer(1, &appended(key, (10, 30, 1), 1, Kind::Entries, None));
    assert_eq!(appends(&f, key, 1), Vec::<Vec<bool>>::new(), "the first entry waits for its flush");
    f.durable();
    assert_eq!(appends(&f, key, 1), [vec![true]], "and goes at it");
    f.by_peer(1, &appended(key, (10, 30, 1), 2, Kind::Entries, None));
    assert_eq!(asks(&mut f), [(n, KEEP, x)], "the first entry applies: it asks to keep");
    f.done();
}

/// O9: a home copy not founding takes neither a hand-over nor its election
/// timeout while its log holds no batch, the leader's empty entry alone,
/// nor while the batch it holds is not flushed. Once the first entry is
/// flushed, the founder down for good, it stands at its timeout and the
/// third server elects it: its own entry commits the first entry, held
/// once.
#[test]
fn o9_a_home_copy_not_founding_stands_once_the_first_entry_it_holds_is_flushed() {
    let (x, first) = first_entry();
    let mut t = follower(x);
    let (key, mut ms) = ((x, 0), 0);
    t.heartbeat(key, 1, 1);
    t.feed(key, 1, &[&[]], false);
    t.by_peer(1, &timeout_now(key, 10, 30, 1));
    assert!(!asked(&t, key, 1), "the leader's empty entry is no batch: a hand-over asks no vote");
    assert!(!stands(&mut t, key, 2, &mut ms), "nor does its election timeout");
    t.by_peer(1, &append(key, (10, 30, 1), (1, 1), 0, Kind::Entries, None, &[(1, Some(&first))]));
    t.by_peer(1, &timeout_now(key, 10, 30, 1));
    assert!(!asked(&t, key, 1), "the first entry is not flushed: no vote");
    assert!(!stands(&mut t, key, 2, &mut ms));
    t.durable();
    assert!(stands(&mut t, key, 2, &mut ms), "the first entry flushed: it stands");
    t.by_peer(2, &grant(key, 20, 2, true));
    t.durable();
    t.by_peer(2, &grant(key, 20, 2, false));
    assert!(t.view(key).leads, "server 2 elects it in term 2");
    t.durable();
    t.by_peer(2, &appended(key, (20, 30, 2), 3, Kind::Entries, None));
    let v = t.view(key);
    assert_eq!((v.commit, v.applied), (3, 3), "its own entry commits the first entry");
    assert_eq!(t.peers.entries(key).values().filter(|e| !e.1.is_empty()).count(), 1, "held once");
    t.done();
}

/// O10: the founder, back with its empty entry alone, asks a vote and the
/// log rule refuses it; the copy that holds the first entry stands, the
/// founder elects it, and its append hands the founder the first entry,
/// which commits once.
#[test]
fn o10_the_founder_back_without_the_first_entry_follows_the_copy_that_holds_it() {
    let (x, first) = first_entry();
    let mut t = follower(x);
    let (key, mut ms) = ((x, 0), 0);
    t.heartbeat(key, 1, 1);
    t.feed(key, 1, &[&[], &first], false);
    assert!(stands(&mut t, key, 1, &mut ms), "the first entry flushed: it stands");
    t.by_peer(1, &pre_vote(key, 10, 2, (1, 1)));
    t.durable();
    assert_eq!(granted(&t, key, 1), Some(false), "the founder's log lacks the first entry: refused");
    t.by_peer(1, &grant(key, 10, 2, true));
    t.durable();
    t.by_peer(1, &grant(key, 10, 2, false));
    assert!(t.view(key).leads, "the founder elects it in term 2");
    t.durable();
    t.by_peer(1, &refused(key, 10, 2, 2, (1, 1)));
    assert_eq!(appends(&t, key, 1), [vec![true, false]], "the founder is handed the first entry, then its own");
    t.by_peer(1, &appended(key, (10, 30, 2), 3, Kind::Entries, None));
    let v = t.view(key);
    assert_eq!((v.commit, v.applied), (3, 3), "the first entry commits");
    assert_eq!(t.peers.entries(key).values().filter(|e| !e.1.is_empty()).count(), 1, "held once");
    t.done();
}

/// O11: a close after the create was asked, its create landing anyway:
/// the reopen reads the candidate the dir holds now, asks the store with
/// it at once, hears its own and founds on it (HEAL 2.3, "The wait").
#[test]
fn o11_a_reopen_after_a_close_mid_create_founds_on_the_candidate_written() {
    let mut t = booted(&[], [7; 16]);
    let n = t.open(NAME);
    let [(_, WRITE, c)] = asks(&mut t)[..] else { panic!("it writes") };
    answer(&mut t, n, WRITE, c);
    assert_eq!(asks(&mut t), [(n, CREATE, c)]);
    t.step(NodeIn::Line(LineCall::Close { resource: n }));
    assert_eq!(asks(&mut t), [(n, LEAVE, [0; 16])]);
    answer(&mut t, n, CREATE, c);
    let again = t.open(NAME);
    assert_eq!(asks(&mut t), [(again, CREATE, c)], "the candidate written goes to the store at once");
    answer(&mut t, again, CREATE, c);
    assert_eq!(t.node.id(again), Some(c), "its own: it founds on it");
    t.elect((c, 0), 1);
    assert!(first_batch(&t, c).is_some(), "it proposes the first entry");
    assert_eq!(asks(&mut t), [(again, KEEP, c)], "which applies: it keeps");
    answer(&mut t, again, KEEP, c);
    assert!(answered(&mut t), "once kept, the open answers");
    t.done();
}

/// O12: a close after the founder heard its own candidate, before its
/// first entry applies, proposed or not: the reopen asks the store with
/// that candidate again and founds on it; its copy restores what the
/// journal holds, one first entry lands, and once kept the open answers.
#[test]
fn o12_a_reopen_after_a_close_before_the_first_entry_applies_founds_on_the_same_candidate() {
    for proposed in [false, true] {
        let (mut t, n, c) = founder([7; 16]);
        let key = (c, 0);
        if proposed {
            t.by_peer(1, &timeout_now(key, 10, 30, 0));
            t.durable();
            t.by_peer(1, &grant(key, 10, 1, false));
            assert!(first_batch(&t, c).is_some(), "it leads and proposes the first entry, not applied");
        }
        t.step(NodeIn::Line(LineCall::Close { resource: n }));
        assert_eq!(asks(&mut t), [(n, LEAVE, c)]);
        let again = t.open(NAME);
        assert_eq!(asks(&mut t), [(again, CREATE, c)], "proposed {proposed}: the candidate goes to the store again");
        answer(&mut t, again, CREATE, c);
        assert_eq!(t.node.id(again), Some(c), "its own: it founds on it again");
        if !t.out.restores.is_empty() {
            t.restore();
        }
        let term = t.view(key).term + 1;
        t.elect(key, term);
        assert_eq!(asks(&mut t), [(again, KEEP, c)], "proposed {proposed}: the first entry applies, so it keeps");
        let firsts = t.peers.entries(key).values().filter(|e| !e.1.is_empty()).count();
        assert_eq!(firsts, 1, "proposed {proposed}: one first entry");
        answer(&mut t, again, KEEP, c);
        assert!(answered(&mut t), "proposed {proposed}: once kept, the open answers");
        t.done();
    }
}

/// O13: a home copy not founding, closed and opened again in the life,
/// restores its log: on the leader's empty entry alone it may not stand;
/// on the first entry, flushed and not applied, it may (HEAL 2.3, "The
/// first entry"; `consensus`'s restored gate).
#[test]
fn o13_a_restored_home_copy_not_founding_stands_only_once_its_log_holds_a_batch() {
    let (x, first) = first_entry();
    for batch in [false, true] {
        let mut t = follower(x);
        let (key, mut ms) = ((x, 0), 0);
        t.heartbeat(key, 1, 1);
        let fed: &[&[u8]] = if batch { &[&[], &first] } else { &[&[]] };
        t.feed(key, 1, fed, false);
        assert_eq!(t.node.id(1), Some(x), "the follower's open is the life's first");
        t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
        assert_eq!(asks(&mut t), [(1, LEAVE, x)]);
        let again = t.open(NAME);
        assert_eq!(asks(&mut t), [], "batch {batch}: the id is kept, so it opens at once");
        assert_eq!(t.out.restores.len(), 1, "batch {batch}: its copies wait for the journal");
        t.restore();
        assert_eq!(t.node.id(again), Some(x));
        assert_eq!(stands(&mut t, key, 2, &mut ms), batch, "batch {batch}: it stands only on a batch");
        t.done();
    }
}

/// O14: the founder leads and proposes its first entry, loses the lead
/// before it commits, and gains it again with the first entry in its log:
/// it proposes no second, and once that one applies it asks to keep.
#[test]
fn o14_the_founder_that_gains_the_lead_again_proposes_no_second_first_entry() {
    let (mut f, n, x) = founder([7; 16]);
    let key = (x, 0);
    f.by_peer(1, &timeout_now(key, 10, 30, 0));
    f.durable();
    f.by_peer(1, &grant(key, 10, 1, false));
    assert!(first_batch(&f, x).is_some(), "it leads and proposes the first entry");
    f.unseat(key);
    assert!(!f.view(key).leads, "it loses the lead before the first entry commits");
    f.elect(key, 3);
    let firsts = f.peers.entries(key).values().filter(|e| !e.1.is_empty()).count();
    assert_eq!(firsts, 1, "gained again with the first entry in its log: no second");
    assert_eq!(asks(&mut f), [(n, KEEP, x)], "the first entry applies: it keeps");
    f.done();
}

/// O15: the store names an id that no server running holds. Its home copy
/// may not stand and hears of no leader: at 10 s from the open the take
/// holds one kind 15, the open's number and the wall time of the open,
/// and no later take holds another. A root call it runs is `unknown` then,
/// and the main thread ends the run. A copy that heard a leader's
/// heartbeat first says nothing (spec/HEAL.md 2.3, "Wired").
#[test]
fn o15_an_adopted_id_no_server_holds_says_once_that_it_waits_for_a_holder() {
    let waits = |t: &mut T| -> Vec<Vec<u8>> {
        let took = t.take(1 << 16);
        items(&took).into_iter().filter(|i| i.0 == wire::line::item::WAITS).map(|i| i.1).collect()
    };
    for heard in [false, true] {
        let mut t = booted(&[], [7; 16]);
        t.tick(5);
        let n = t.open(NAME);
        let [(_, WRITE, c)] = asks(&mut t)[..] else { panic!("it writes") };
        let x = [9; 16];
        answer(&mut t, n, WRITE, c);
        answer(&mut t, n, CREATE, x);
        answer(&mut t, n, KEEP, x);
        assert_eq!(t.node.id(n), Some(x), "it opens with the stored id");
        if heard {
            t.heartbeat((x, 0), 1, 1);
        }
        t.client(9);
        assert_eq!(t.messages(9, &call::root_call(0, NAME, 5)), []);
        t.tick(10_004);
        assert_eq!(waits(&mut t), Vec::<Vec<u8>>::new(), "under 10 s: nothing said");
        t.step(NodeIn::Tick { steady_ns: 10_005 * 1_000_000, wall_ms: 1_700_000_010_005 });
        assert_eq!(t.out.wake, !heard, "the main thread is woken for it");
        let answered = t.out.frames.iter().filter(|f| f.0 == 9).count();
        assert_eq!(answered, usize::from(!heard), "a root call it runs is answered");
        let mut said = Vec::new();
        if !heard {
            wire::num::put_varint(&mut said, n);
            wire::num::put_varint(&mut said, 1_700_000_000_005);
        }
        let want: Vec<Vec<u8>> = if heard { vec![] } else { vec![said] };
        assert_eq!(waits(&mut t), want, "at 10 s, once, unless a leader was heard");
        t.tick(30_000);
        assert_eq!(waits(&mut t), Vec::<Vec<u8>>::new(), "and never again");
        t.done();
    }
}

#[test]
fn o16_the_settings_logged_are_the_options_but_for_the_methods_and_the_check() {
    use wire::Reader;
    let mut t = booted(&[], [7; 16]);
    let field = |n: &str, v| (String::from(n), v);
    let own = [field("methods", Value::Text("add".into())), field("check", Value::Bool(true))];
    let kept = [field("rows", Value::Bool(true)), field("other", Value::Int(1))];
    let mut with = Vec::new();
    put_value(&mut with, &Value::Object([&kept[..1], &own, &kept[1..]].concat()));
    t.step(NodeIn::Line(LineCall::Open { name: NAME, options: &with }));
    let [(n, WRITE, c)] = asks(&mut t)[..] else { panic!("the first ask writes a candidate") };
    answer(&mut t, n, WRITE, c);
    answer(&mut t, n, CREATE, c);
    t.elect((c, 0), 1);
    let logged = t.peers.journal.values().find_map(|r| {
        let RowBody::Entry { batch, .. } = &r.body else { return None };
        let read = wire::batch::read(batch, &mut Keys::new()).ok()?;
        read.records().find_map(|r| match Reader::new(r.bytes).system_record().ok()?.body {
            wire::system::Body::Settings(s) => Some(s.options.to_vec()),
            _ => None,
        })
    });
    let mut want = Vec::new();
    put_value(&mut want, &Value::Object(kept.to_vec()));
    assert_eq!(logged, Some(want));
}

/// O17: an open waits for a table a live server holds. `io` names the
/// holder (form 15): the take holds one kind 15, the open's number and the
/// wall time of the open, and a client's check of the name, `retry` until
/// then, is answered `moved` to the holder. So does each naming after it, as
/// of another holder or, with no address, of a table that is broken; one for
/// an open not waiting is dropped. A holder at this server's own address, a
/// dead start's from another computer, or none sends nobody to this server
/// again: `retry`. Once the store answers and the open goes on, the check
/// reaches the open (spec/DISK.md 2.3, 2.10).
#[test]
fn o17_an_open_that_waits_on_a_holder_says_so_and_sends_checks_there() {
    let waits = |t: &mut T| -> Vec<Vec<u8>> {
        let took = t.take(1 << 16);
        items(&took).into_iter().filter(|i| i.0 == wire::line::item::WAITS).map(|i| i.1).collect()
    };
    let mut t = booted(&[], [7; 16]);
    t.tick(5);
    t.client(1);
    let n = t.open(NAME);
    let [(_, WRITE, c)] = asks(&mut t)[..] else { panic!("it writes") };
    let early = A { retry: Some(kernel::EARLY_MS), ..a(1, 0, RETRY) };
    assert_eq!(t.send(1, &[w(0, 0, 1)]), [early.sent()], "no holder named: retry");
    let holder = "10.0.0.2:4000";
    t.step(NodeIn::Hand(Hand::Holder { resource: n, address: holder }));
    assert!(t.out.wake, "the main thread is woken for it");
    let mut said = Vec::new();
    wire::num::put_varint(&mut said, n);
    wire::num::put_varint(&mut said, 1_700_000_000_005);
    assert_eq!(waits(&mut t), [&said[..]], "one kind 15");
    let moved = A { retry: Some(kernel::EARLY_MS), ..a(1, 1, MOVED) }.to(holder);
    assert_eq!(t.send(1, &[w(1, 0, 1)]), [moved.sent()], "moved to the holder, after an early ask's wait");
    t.step(NodeIn::Hand(Hand::Holder { resource: n + 1, address: "other:1" }));
    assert_eq!(waits(&mut t), Vec::<Vec<u8>>::new(), "an open not waiting");
    for (ask, address) in [(9, "me:1"), (10, "")] {
        t.step(NodeIn::Hand(Hand::Holder { resource: n, address }));
        assert_eq!(waits(&mut t), [&said[..]], "said again: {address:?}");
        let early = A { retry: Some(kernel::EARLY_MS), ..a(1, ask, RETRY) };
        assert_eq!(t.send(1, &[w(ask, 0, 1)]), [early.sent()], "{address:?}: retry");
    }
    let x = id();
    answer(&mut t, n, WRITE, c);
    answer(&mut t, n, CREATE, x);
    answer(&mut t, n, KEEP, x);
    assert_eq!(t.node.id(n), Some(x), "the open goes on");
    assert_eq!(t.send(1, &[w(2, 0, 1)])[0], a(1, 2, NO_LEADER).hints(NONE).sent());
    t.done();
}

/// O18: the store says that the candidate asked with is gone: the open
/// draws another, and founds on it.
#[test]
fn o18_a_candidate_dropped_since_is_drawn_again() {
    let old = [0x31; 16];
    let held = kernel::Known { name: NAME, dir: Dir::Candidate(old), home: Held::Nothing };
    let mut t = booted(&[held], [7; 16]);
    let n = t.open(NAME);
    assert_eq!(asks(&mut t), [(n, CREATE, old)], "it asks with the candidate held");
    answer(&mut t, n, LOOK, old);
    let [(_, WRITE, c)] = asks(&mut t)[..] else { panic!("it begins again") };
    assert_ne!(c, old, "with a candidate of its own");
    answer(&mut t, n, WRITE, c);
    assert_eq!(asks(&mut t), [(n, CREATE, c)]);
    answer(&mut t, n, CREATE, c);
    assert_eq!(t.node.id(n), Some(c), "it opens with that one");
    t.done();
}
