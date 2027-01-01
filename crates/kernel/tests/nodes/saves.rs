//! N-saves (spec/HEAL.md 2.10, "What Node does" and "A take loads a
//! save"): one save of a group, a step at a time, and a life begun at one.
//! `tests/sessions.rs` holds the same of a cluster's seeded runs; the rows
//! here are a founded table's: its members, its system records and what a
//! copy does next.

use alloc::collections::BTreeMap;

use super::subs::sub_msg;
use super::*;
use crate::common::peers::{append, timeout_now, Key};
use crate::common::saves::{self, File};
use kernel::found::{Dir, Held};
use kernel::opens::{CREATE, KEEP, WRITE};
use kernel::saves::Save;
use wire::batch;
use wire::rows::{Change, Conf, MemberChange};
use wire::tape::Hand;
use wire::value::Keys;

#[path = "../common/records.rs"]
mod records;

/// The dials of a server that votes only where its groups' logs say so.
const LOGGED: kernel::Dials = kernel::Dials { members_vote: false, ..peers::DIALS };

/// Server 0, which leads a table it founded alone, with writes to each
/// group; and the table's id.
pub(super) fn lone() -> ([u8; 16], T) {
    let mut t = T::made(&NodeOpts { ids: &[], members: &MEMBERS[..1], consensus: LOGGED, ..OPTS });
    let n = t.open(NAME);
    let x = t.stores[0].id;
    for form in [WRITE, CREATE, KEEP] {
        t.step(NodeIn::Store { resource: n, form, id: x });
        for ms in [2, 60, 120] {
            t.durable();
            t.tick(ms);
        }
    }
    t.client(1);
    for k in 1..=4 {
        t.send(1, &[w(2 * k, 0, k), W { stream: 6, ..w(2 * k + 1, 1, k) }]);
        t.durable();
    }
    (x, t)
}

/// The journal of such a table; then, by hand, what growth to three voters
/// logs in group 0, a tail another leader cut, and one more entry, of a
/// system record.
pub(super) fn founded() -> ([u8; 16], Vec<Row>) {
    let (x, mut t) = lone();
    let v = t.view((x, 0));
    assert!(v.leads && v.commit > 4 && v.applied == v.commit, "it leads its table alone: {v:?}");
    let mut rows: Vec<Row> = t.peers.journal.values().cloned().collect();
    let (term, last) = (v.term, v.commit);
    let batches = rows.iter().rev().filter(|r| r.group.group == 0).filter_map(|r| match &r.body {
        RowBody::Entry { batch, .. } if !batch.is_empty() => Some(batch),
        _ => None,
    });
    let before = batches.clone().map(|b| batch::read(b, &mut Keys::new()).unwrap()).next().unwrap();
    // The version taken up once more, so its record is a later one's than
    // the placement's.
    let head = batch::Head { base: before.head().base + u64::from(before.count()), term: term + 1, ..before.head() };
    let mut taken = Vec::new();
    batch::begin(&mut taken);
    taken.extend(records::version_taken(1));
    batch::seal(&mut taken, &head, 1).unwrap();
    let simple = |change, peer| Conf::Simple(MemberChange { change, peer });
    let grown = [simple(Change::Learner, 10), simple(Change::Learner, 20), Conf::Enter([10, 20]), Conf::Leave];
    let mut more = Vec::new();
    for (index, change) in (last + 1..).zip(grown) {
        more.push(RowBody::Member { index, term, change });
        more.push(RowBody::Hard { term, vote: 30, commit: index });
    }
    let at = last + 5;
    more.push(RowBody::Entry { index: at, term, batch: Vec::new() });
    more.push(RowBody::Hard { term: term + 1, vote: 20, commit: last + 4 });
    more.push(RowBody::Cut { from: at });
    more.push(RowBody::Entry { index: at, term: term + 1, batch: taken });
    more.push(RowBody::Hard { term: term + 1, vote: 20, commit: at });
    for (body, chain) in more.into_iter().zip(t.peers.last_chain() + 1..) {
        rows.push(Row { chain, group: tape::Group { resource: x, group: 0 }, body });
    }
    (x, rows)
}

/// Server 1 in a new life, its folder holding the table's id: what its log
/// holds, a boot does not know.
pub(super) fn after(x: [u8; 16]) -> T {
    among(x, &MEMBERS)
}

/// The same, `members` the servers it is told of.
pub(super) fn among(x: [u8; 16], members: &[Member<'_>]) -> T {
    ringed(x, members, OPTS.dials.ring_cap)
}

/// As [`among`], each group's ring of `ring_cap` bytes.
pub(super) fn ringed(x: [u8; 16], members: &[Member<'_>], ring_cap: u64) -> T {
    let known = [kernel::Known { name: NAME, dir: Dir::Id(x), home: Held::Nothing }];
    let consensus = kernel::Dials { held: true, ..LOGGED };
    let dials = Dials { ring_cap, ..OPTS.dials };
    T::made(&NodeOpts { ids: &known, member: PEER, members, consensus, dials, ..OPTS })
}

/// That life begun at the saves in `whole` and the rows of
/// `journal` above them.
pub(super) fn life(x: [u8; 16], journal: &[Row], whole: &BTreeMap<Key, File>) -> T {
    let mut t = after(x);
    t.open(NAME);
    assert_eq!(t.out.restores[0].applied, [0; 2], "its groups hold nothing");
    saves::take(x, journal, whole, |i| {
        t.step(i);
    });
    t
}

/// Group `g`'s save, whole, or what its first step said.
pub(super) fn save(t: &mut T, x: [u8; 16], group: u16) -> Option<File> {
    saves::save(tape::Group { resource: x, group }, |i| {
        t.step(i);
        t.out.save.take().expect("a save's step answers")
    })
}

/// Wherever in the log a life saves its groups, a life begun at the saves
/// and the lines after them is the life begun at every line: its saves
/// byte for byte (rows, records in force, members), its copies, the pictures
/// it gives, and what it asks when told to stand. A config that is joint is not saved.
#[test]
fn n_saves_a_life_begun_at_a_save_is_the_life_begun_at_the_whole_log() {
    let (x, rows) = founded();
    let none = BTreeMap::new();
    let end = |whole: &BTreeMap<Key, File>| {
        let mut t = life(x, &rows, whole);
        let own = [0, 1].map(|g| save(&mut t, x, g).expect("nothing waits"));
        let voters = [0, 1].map(|g| t.node.stored_voters(1, g));
        let views = [0, 1].map(|g| t.view((x, g)));
        // A saved row gives no notice: the main thread reads the rows only
        // once the open is answered.
        let opened: Vec<_> = items(&t.take(1 << 16)).into_iter().filter(|i| i.0 == wire::line::item::OPENED).collect();
        // A client that reads each group whole: the rows, and the entry
        // they are good at, which no entry since the save told `flow`.
        t.client(3);
        let subs = [0, 1].map(|g| sub_msg(1 + u64::from(g), x, wire::flow::WHOLE, wire::flow::STATE, g, &[], None));
        t.frame(3, &framed(&subs.concat(), 1));
        let pictures = t.out.frames.clone();
        t.by_peer(0, &timeout_now((x, 0), 30, 10, views[0].term));
        let stands = (t.out.rows.clone(), t.out.frames.clone());
        t.done();
        (own, voters, views, opened, stands, pictures)
    };
    let want = end(&none);
    assert_eq!((want.1[0].as_deref(), want.3.len()), (Some(&[10, 20, 30][..]), 1), "grown to three voters, and open");
    for f in &want.0 {
        let mut records = 0;
        wire::snapshot::read(&f.bytes).unwrap().tables.system(|_, _| records += 1);
        assert!(records > 0, "the group's records in force are in its save");
    }
    assert!(matches!(want.4 .0[..], [Row { body: RowBody::Hard { vote: 10, .. }, .. }]), "it stands: {:?}", want.4);
    // The line that commits the joint config, and none before or after it.
    let enter = rows.iter().position(|r| matches!(r.body, RowBody::Member { change: Conf::Enter(_), .. }));
    let joint = enter.unwrap() + 2;
    let mut saved = 0;
    for k in 0..=rows.len() {
        let mut t = life(x, &rows[..k], &none);
        let mut whole = BTreeMap::new();
        for g in 0..2 {
            if let Some(f) = save(&mut t, x, g) {
                whole.insert((x, g), File { mark: rows[..k].last().map_or(0, |r| r.chain), ..f });
            }
        }
        assert!(k != joint || !whole.contains_key(&(x, 0)), "a joint config is not saved");
        saved += whole.len();
        let got = end(&whole);
        let at = format!("saved at line {k}: {} groups", whole.len());
        assert!(got.0 == want.0, "{at}: its saves");
        assert_eq!((got.1, got.2), (want.1.clone(), want.2), "{at}: its members and copies");
        assert_eq!(got.3, want.3, "{at}: the open's answer");
        assert_eq!(got.4, want.4, "{at}: what it does told to stand");
        assert_eq!(got.5, want.5, "{at}: the pictures it gives");
    }
    assert!(saved > rows.len(), "{saved} saves at {} lines", rows.len());
}

/// A leader whose life began at a save never read the entries before it. A
/// server with none is given the save, and one that has come as far as the
/// save each entry after it as it was logged, each config change in its
/// place: the journal's rows hold them.
#[test]
fn n_saves_entries_after_a_save_reach_a_server_with_their_config_changes() {
    let (x, rows) = founded();
    let key = (x, 0);
    let changes =
        |rows: &[Row]| rows.iter().filter(|r| r.group.group == 0 && matches!(r.body, RowBody::Member { .. })).count();
    // The first save that stands after a change, with more to come.
    let (file, mark) = (1..rows.len())
        .filter(|&k| changes(&rows[..k]) > 0)
        .find_map(|k| {
            let mark = rows[k - 1].chain;
            save(&mut life(x, &rows[..k], &BTreeMap::new()), x, 0).map(|f| (f, mark))
        })
        .expect("a save");
    let saved = wire::snapshot::read(&file.bytes).unwrap().head.index;
    let whole = BTreeMap::from([(key, File { mark, ..file })]);
    let (v, me) = (life(x, &rows, &whole).view(key), 10);
    // A life begun at the save that leads, told that server 0's log ends at
    // `hint`.
    let told = |hint: (u64, u64)| {
        let mut t = life(x, &rows, &whole);
        t.by_peer(0, &timeout_now(key, 30, me, v.term));
        t.durable();
        t.by_peer(2, &peers::voted(key, 20, me, v.term + 1));
        assert!(t.view(key).leads, "{:?}", t.view(key));
        let mut m = Vec::new();
        let a = wire::raft::Appended {
            head: peers::head(key, 30, me, v.term + 1),
            index: v.commit,
            hint_index: hint.0,
            hint_term: hint.1,
            kind: Kind::Entries,
            refused: true,
            context: None,
            unhealthy: false,
        };
        wire::raft::put_appended(&mut m, &a).unwrap();
        t.by_peer(0, &m);
        t.durable();
        t.tick(1_000);
        t.tick(1_001);
        t
    };
    let held: BTreeMap<u64, Row> = rows.iter().filter(|r| r.group.group == 0).fold(BTreeMap::new(), |mut held, r| {
        if let RowBody::Cut { from } = r.body {
            held.split_off(&from);
        }
        held.extend(r.entry().map(|e| (e.0, r.clone())));
        held
    });
    let last = held[&saved].entry().unwrap().1;
    let none = told((0, 0));
    assert_eq!((none.out.backs.len(), none.out.fills.len()), (0, 1), "one that has nothing is given the save");
    let mut t = told((saved, last));
    assert_eq!(t.out.fills, [], "one that has come as far is given no save");
    let b = t.out.backs[0].clone();
    assert_eq!((b.first, b.last, b.voter), (saved + 1, v.commit, 0), "what its log does not hold");
    let list: Vec<Row> = held.range(b.first..).map(|(_, r)| r.clone()).collect();
    t.step(NodeIn::Back { group: b.group, rows: &list });
    t.by_peer(0, &peers::appended(key, (30, me, v.term + 1), 0, Kind::Heartbeat, None));
    let mut got = Vec::new();
    for (_, f) in t.out.frames.iter().filter(|f| f.0 == peers::LINK) {
        for m in frame::read(f, frame::CAP).unwrap().messages() {
            if let Ok(wire::raft::Raft::Append(a)) = wire::raft::read(m.verb, m.flags, m.body, u64::MAX) {
                got.extend(a.entries().filter_map(|e| match e.data {
                    wire::raft::Data::Member(c) => Some((e.index, c)),
                    _ => None,
                }));
            }
        }
    }
    let changes = held.values().filter_map(|r| match r.body {
        RowBody::Member { index, change, .. } if index > saved => Some((index, change)),
        _ => None,
    });
    let want: Vec<_> = changes.collect();
    assert_eq!((got, want.len()), (want, 4), "two learners, the joint config and its leave");
}

/// The main thread reads a group as of its last take, and a group that has
/// loaded rows and changes none wakes it for no take: so its rows stand as
/// one left them.
#[test]
fn n_saves_loaded_rows_are_read_with_no_take() {
    let (x, rows) = founded();
    let mut t = life(x, &rows, &BTreeMap::new());
    let file = save(&mut t, x, 1).expect("nothing waits");
    let mut t = after(x);
    t.open(NAME);
    t.take(1 << 16);
    for (part, at, bytes) in saves::runs(&file.bytes) {
        t.step(NodeIn::Load { group: tape::Group { resource: x, group: 1 }, file: (1, 1, 1), part, at, bytes });
        assert!(!t.out.wake, "a wake at part {part}");
    }
    // Call 6's form 4, the count of the rows there.
    assert_eq!(t.read(4, &[]), [1]);
}

/// The lines after a save's mark may begin past the save, where a later cut
/// drops them, and give an older hard state than the save's, where a crash
/// took the last ones: the save stands. With no such cut they leave out an
/// entry, and no copy may start without it.
#[test]
fn n_saves_lines_that_skip_an_entry_no_cut_drops_stop_the_server() {
    let (x, rows) = founded();
    let mut t = life(x, &rows, &BTreeMap::new());
    let own = save(&mut t, x, 0).expect("nothing waits");
    let index = wire::snapshot::head(&own.bytes).unwrap().0.index;
    let group = tape::Group { resource: x, group: 0 };
    let mut more: Vec<Row> = Vec::new();
    for (body, chain) in [
        RowBody::Entry { index: index + 2, term: 1, batch: Vec::new() },
        RowBody::Entry { index: index + 3, term: 1, batch: Vec::new() },
        RowBody::Cut { from: index + 1 },
        RowBody::Hard { term: 1, vote: 10, commit: 1 },
    ]
    .into_iter()
    .zip(1..)
    {
        more.push(Row { chain, group, body });
    }
    let whole = BTreeMap::from([((x, 0), own.clone())]);
    assert!(save(&mut life(x, &more, &whole), x, 0) == Some(own), "cut: the save alone");
    let skips = catch_unwind(AssertUnwindSafe(|| life(x, &more[..2], &whole)));
    assert!(skips.is_err(), "entries {} and {} with none before them", index + 2, index + 3);
}

/// What a step of a save answers but its bytes: a group with an entry to
/// apply waits, a save begun again starts over, and a table closed, or lost
/// to another server, has nothing to save, now or at a save under way.
#[test]
fn n_saves_a_save_waits_for_what_is_logged_and_ends_with_its_table() {
    let of = |group| tape::Group { resource: id(), group };
    let step = |t: &mut T, group, begins| {
        t.step(NodeIn::Save { group: of(group), begins });
        t.out.save.take().expect("a save's step answers")
    };
    let mut t = applied();
    assert_eq!(step(&mut t, 0, false), Save::Gone, "none begun");
    assert_eq!(t.send(1, &[w(1, 0, 2)]), []);
    assert_eq!(step(&mut t, 0, true), Save::Waits, "an entry logged and not applied");
    assert_eq!(step(&mut t, 0, false), Save::Waits);
    t.commits(0);
    assert_eq!(t.send(1, &[w(2, 0, 3)]), []);
    let Save::Head(h) = step(&mut t, 0, false) else { panic!("applied up to where it began") };
    assert_eq!((h.index, h.hard.0), (3, 1), "a later entry waits for no save");
    let Save::Head(h) = step(&mut t, 1, true) else { panic!("the other group beside it") };
    assert_eq!(h.index, 1);
    assert_eq!(step(&mut t, 0, true), Save::Waits, "begun again: the later entry too");
    assert!(matches!(step(&mut t, 1, false), Save::Rows(_)));
    t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: "" }));
    assert_eq!([0, 1].map(|g| step(&mut t, g, false)), [Save::Gone, Save::Gone], "lost");
    let mut t = applied();
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    assert_eq!(step(&mut t, 0, true), Save::Gone, "closed");
}

/// A save begun with entries logged and not committed goes on once a new
/// leader has cut them, though the log stays shorter than it was: a group
/// gone quiet after it is saved.
#[test]
fn n_saves_a_save_waits_for_no_entry_that_was_cut() {
    let (mut t, key) = (T::cluster(), T::key(1));
    let group = tape::Group { resource: key.0, group: key.1 };
    let leads = |t: &mut T, n, term, prev, commit, entries: &[_]| {
        let (from, me) = (t.peers.id(n), t.peers.me_id());
        t.by_peer(n, &append(key, (from, me, term), prev, commit, Kind::Entries, None, entries));
        t.durable();
    };
    let step = |t: &mut T, begins| {
        t.step(NodeIn::Save { group, begins });
        matches!(t.out.save.take(), Some(Save::Head(h)) if h.index == 2)
    };
    leads(&mut t, 1, 1, (0, 0), 1, &[(1, None), (1, None), (1, None)]);
    assert!(!step(&mut t, true), "entries 2 and 3 may yet be committed");
    leads(&mut t, 2, 2, (1, 1), 2, &[(2, None)]);
    assert!(step(&mut t, false), "entry 3 is gone, and all the log holds is applied");
    t.done();
}

/// A table lost while its saves load, at any run of them, and taken again:
/// a group half loaded begins once more, one whole takes up its save's head
/// alone, and each is what one loaded at once is.
#[test]
fn n_saves_a_table_lost_while_its_saves_load_is_taken_again_whole() {
    let (x, rows) = founded();
    let none = BTreeMap::new();
    let mut t = life(x, &rows, &none);
    let whole: BTreeMap<Key, File> = (0..2)
        .map(|g| ((x, g), File { mark: rows.last().unwrap().chain, ..save(&mut t, x, g).expect("nothing waits") }))
        .collect();
    let mut held = Vec::new();
    for stop in 0..=6 {
        let mut t = after(x);
        t.open(NAME);
        let mut runs = 0;
        saves::take(x, &rows, &whole, |i| {
            if runs == stop {
                t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: "10.0.0.2:4000" }));
            }
            t.step(i);
            runs += 1;
        });
        assert_eq!(runs, 7, "three runs a save, then the lines after them");
        t.step(NodeIn::Store { resource: 1, form: KEEP, id: x });
        let applied = t.out.restores[0].applied;
        held.push(applied.map(|a| a > 0));
        saves::again(x, applied, &rows, &whole, |i| {
            t.step(i);
        });
        for g in 0..2 {
            let got = save(&mut t, x, g).unwrap_or_else(|| panic!("lost after {stop} runs: group {g} waits"));
            assert!(got.bytes == whole[&(x, g)].bytes, "lost after {stop} runs: group {g}'s save");
        }
        t.done();
    }
    let (none, one, both) = ([false; 2], [true, false], [true; 2]);
    assert_eq!(held, [none, none, none, one, one, one, both], "which groups hold their rows");
}

/// A run of a save read for a restore whose table closed meanwhile is
/// passed over, as the restore's rows are.
#[test]
fn n_saves_a_save_read_for_a_table_closed_meanwhile_changes_nothing() {
    let (x, rows) = founded();
    let own = save(&mut life(x, &rows, &BTreeMap::new()), x, 0).expect("nothing waits");
    let whole = BTreeMap::from([((x, 0), own)]);
    let mut t = after(x);
    t.open(NAME);
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    let mut steps = 0;
    saves::take(x, &rows, &whole, |i| {
        t.step(i);
        steps += 1;
    });
    assert_eq!((steps, t.node.copies().count()), (4, 0));
}

/// A table closed while its saves load, at any run of them, and opened again
/// at once, or lost and taken again at once: the runs and rows still to come
/// are of the restore dropped, and its copies load those of their own.
#[test]
fn n_saves_a_table_asked_again_while_its_saves_load_takes_only_its_own() {
    let (x, rows) = founded();
    let none = BTreeMap::new();
    let mut t = life(x, &rows, &none);
    let whole: BTreeMap<Key, File> = (0..2)
        .map(|g| ((x, g), File { mark: rows.last().unwrap().chain, ..save(&mut t, x, g).expect("nothing waits") }))
        .collect();
    for (stop, lost) in (0..=6).flat_map(|stop| [(stop, false), (stop, true)]) {
        let case = format!("after {stop} runs, {}", if lost { "lost" } else { "closed" });
        let mut t = after(x);
        t.open(NAME);
        let (mut runs, mut applied) = (0, [0; 2]);
        saves::take(x, &rows, &whole, |i| {
            if runs == stop && lost {
                t.step(NodeIn::Hand(Hand::Holder { resource: 1, address: "10.0.0.2:4000" }));
                t.step(NodeIn::Store { resource: 1, form: KEEP, id: x });
                applied = t.out.restores[0].applied;
            } else if runs == stop {
                t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
                t.open(NAME);
            }
            t.step(i);
            runs += 1;
        });
        assert_eq!((runs, t.node.copies().count()), (7, 0), "{case}: no copy yet");
        saves::again(x, applied, &rows, &whole, |i| {
            t.step(i);
        });
        for g in 0..2 {
            let got = save(&mut t, x, g).unwrap_or_else(|| panic!("{case}: group {g} waits"));
            assert!(got.bytes == whole[&(x, g)].bytes, "{case}: group {g}'s save");
        }
        t.done();
    }
}

/// A life's saves and loads are on its tape: fed to a new Node, with each
/// run read again from its file, they give the same tape, whose digests
/// hold each save's step. A step that gave another save would part there.
#[test]
fn n_saves_a_tape_with_saves_and_loads_replays() {
    let (x, rows) = founded();
    let rows = &rows[..rows.len() / 2];
    let mut first = life(x, rows, &BTreeMap::new());
    let of = |t: &mut T, g| save(t, x, g).expect("nothing waits");
    let whole = BTreeMap::from([0, 1].map(|g| ((x, g), of(&mut first, g))));
    let mut t = life(x, rows, &whole);
    let _ = [0, 1].map(|g| of(&mut t, g));
    let above = saves::above(x, rows, &whole);
    let mut again = after(x);
    let read = tape::read(&t.tape.buf).unwrap();
    let (mut saved, mut loaded) = (0, 0);
    for e in read.iter() {
        let i = match e {
            tape::Event::Digest { .. } => continue,
            tape::Event::Open { name, options } => NodeIn::Line(LineCall::Open { name, options }),
            tape::Event::Boot { group, first, last, end } => NodeIn::Boot { group, first, last, end, rows: &above },
            tape::Event::Save { group, begins } => {
                saved += 1;
                NodeIn::Save { group, begins }
            }
            tape::Event::Load { group, file, part, at, len } => {
                loaded += 1;
                let bytes = &whole[&(group.resource, group.group)].bytes;
                let run = usize::try_from(at).unwrap()..usize::try_from(at + len).unwrap();
                NodeIn::Load { group, file, part, at, bytes: &bytes[run] }
            }
            e => panic!("no step here makes a {e:?}"),
        };
        again.step(i);
        assert!(t.tape.buf.starts_with(&again.tape.buf), "the replay parts from the tape at {e:?}");
    }
    assert_eq!((again.tape.buf == t.tape.buf, loaded), (true, 6));
    assert!(saved >= 6, "each save's head, rows and tables: {saved} steps");
}
