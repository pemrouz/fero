//! A write sent again is told all its first answer said (spec/SURFACE.md
//! 5.8 pick 16; `src/retell.rs`), at a Node of a cluster of three that
//! drives its own Raft, as `tests/log.rs` does.
//!
//! - Each kind of write in turn, drawn by a seed: its copy's answer holds
//!   the version, the result, the list, the item and the fence the first
//!   one did, whether its entry is in the ring, is read back from the
//!   journal, or has not committed when the copy comes. Red with the kept
//!   answer alone; with a merge's or a push's records counted as one; with
//!   a remove of nothing told its record's version.
//! - One committed and not applied here waits for its apply. Red when it is
//!   fed at once.
//! - An entry the log no longer holds leaves the kept answer.
//! - What waits is bounded: past it a copy is told `retry`. Red when an
//!   answer given does not free its room.

mod common;

extern crate alloc;

use alloc::collections::BTreeMap;

use common::ask::{add, batch, obj, op, remove, set, text, v, Ask, What, O};
use common::draw::Seeded;
use common::peers::{self, appended, framed, hello, key_of, part, Peers, Raft};
use common::IN_GROUPS;
use kernel::flow::Ask as From;
use kernel::{name_hash, Feed, LineCall, LogRead, Node, NodeIn, NodeOpts, NodeOut, RowBody, Tape, Threads};
use wire::answer::Member;
use wire::ask::{begin_ask, AskHead, AskKind, NO_PATH};
use wire::code::{CONFLICT, DONE, FENCED, RETRY};
use wire::frame::{self, end_message, ANSWER};
use wire::link::Role;
use wire::raft::Kind;
use wire::tape::Header;
use wire::value::{Keys, Value};

const MEMBERS: [Member<'static>; 3] = [
    Member { peer: 30, id: [1; 16], address: "me:1" },
    Member { peer: 10, id: [9; 16], address: "peer:2" },
    Member { peer: 20, id: [8; 16], address: "other:3" },
];

const ORDERS: &str = "orders";
const KNOWN: &[kernel::Known<'static>] = &[kernel::Known::kept(ORDERS, name_hash("shop", ORDERS))];
const LINK: u32 = 1;

/// What an answer said, but for its ask number.
#[derive(Clone, Debug, PartialEq)]
struct Told {
    code: u8,
    version: Option<u64>,
    current: Option<u64>,
    result: Option<Vec<u8>>,
    item: Option<u64>,
}

struct T {
    node: Node,
    tape: Tape,
    out: NodeOut,
    peers: Peers,
    ask: u64,
    /// The last number given.
    number: u64,
    told: BTreeMap<u64, Told>,
}

impl Raft for T {
    fn node(&self) -> &Node {
        &self.node
    }

    fn out(&self) -> &NodeOut {
        &self.out
    }

    fn peers(&mut self) -> &mut Peers {
        &mut self.peers
    }

    fn input(&mut self, input: NodeIn<'_>) {
        self.step(input);
    }
}

impl T {
    /// A Node that leads group 0 of `ORDERS`, whose ring holds `ring_cap`
    /// bytes, and the newest entry whatever its size; a client on `LINK`.
    fn new(ring_cap: u64) -> T {
        common::arm();
        let o = NodeOpts {
            project: "shop",
            member: [1; 16],
            disk: [1; 16],
            seed: [7; 16],
            index_key: kernel::index::Key::FIXED,
            members: &MEMBERS,
            disks: &[],
            dials: flow::Dials { ring_cap, ..flow::Dials::default() },
            fresh_ms: 20,
            session_ms: 1_500,
            election_ms: 10,
            consensus: peers::DIALS,
            threads: Threads::One,
            ids: KNOWN,
            one_box: true,
        };
        let mut t = T {
            node: Node::new(&o),
            tape: Tape::new(&Header { epoch: 1, member: [1; 16] }, 1),
            out: NodeOut::default(),
            peers: Peers::new("shop", &MEMBERS, [1; 16], [7; 16]),
            ask: 0,
            number: 0,
            told: BTreeMap::new(),
        };
        t.step(NodeIn::LinkUp { link: LINK, hello: &hello(Role::Client, [0; 16]) });
        t.step(NodeIn::Line(LineCall::Open { name: ORDERS, options: IN_GROUPS }));
        t.gain(ORDERS, 0);
        t
    }

    /// Steps on one input, and keeps each answer it gave the client.
    fn step(&mut self, i: NodeIn<'_>) {
        self.node.step(i, &mut self.tape, &mut self.out);
        self.peers.saw(&self.node, &self.out);
        let mut keys = Keys::new();
        for (_, f) in self.out.frames.iter().filter(|(l, _)| *l == LINK) {
            for m in frame::read(f, frame::CAP).unwrap().messages().filter(|m| m.verb == ANSWER) {
                let a = wire::answer::answer(m.flags, m.body, &mut keys).unwrap();
                assert!(!a.skipped, "every answer is kept");
                let told = Told {
                    code: a.code,
                    version: a.version.map(|v| v.seq()),
                    current: a.current.map(|v| v.seq()),
                    result: a.result.map(<[u8]>::to_vec),
                    item: a.item,
                };
                assert_eq!(self.told.insert(a.ask, told), None, "one answer an ask");
            }
        }
    }

    /// Sends `w` as copy `copy` of number `number`, and gives its ask
    /// number.
    fn send(&mut self, w: &Ask, number: u64, copy: u64) -> u64 {
        self.ask += 1;
        let head = AskHead {
            ask: self.ask,
            kind: AskKind::Write,
            resource: name_hash("shop", ORDERS),
            check: None,
            stream: 5,
            number,
            floor: 0,
            copy,
            call_id: number,
            time_left: 1000,
            before: 0,
            stage: 0,
            path: NO_PATH,
            count: 1 + w.more.len() as u64,
        };
        let mut m = Vec::new();
        let at = begin_ask(&mut m, &head);
        for w in core::iter::once(w).chain(&w.more) {
            m.extend_from_slice(&w.clone().part(&part(0)[..]).bytes());
        }
        end_message(&mut m, at, 0).unwrap();
        self.step(NodeIn::Frame { link: LINK, bytes: &framed(&m) });
        self.ask
    }

    fn next(&mut self) -> u64 {
        self.number += 1;
        self.number
    }

    /// Sends `w`, commits it, and gives its number and what it was told.
    fn write(&mut self, w: &Ask) -> (u64, Told) {
        let n = self.next();
        let a = self.send(w, n, 0);
        self.commit(ORDERS, 0);
        (n, self.told[&a].clone())
    }

    /// Group 0's committed batches in the journal, by index, each with its
    /// row's chain number.
    fn batches(&self) -> BTreeMap<u64, (Vec<u8>, u64)> {
        let key = key_of(ORDERS, 0);
        let entry = |r: &kernel::Row| match &r.body {
            RowBody::Entry { index, batch, .. } if (r.group.resource, r.group.group) == key => {
                Some((*index, (batch.clone(), r.chain)))
            }
            _ => None,
        };
        self.peers.journal.values().filter_map(entry).collect()
    }

    fn feeds(&self) -> Vec<Feed> {
        self.node.feeds().copied().collect()
    }

    /// Gives each feed its entry from the journal, as `io` does.
    fn feed(&mut self) -> u64 {
        let (feeds, b) = (self.feeds(), self.batches());
        for f in &feeds {
            let From::From(at) = f.ask else { panic!("a feed of one entry") };
            assert_eq!((f.next, f.owed, f.to), (None, true, at + 1), "one entry, its start owed");
            let (link, sub) = (f.link, f.sub);
            self.step(NodeIn::Log { link, sub, read: LogRead::From { first: at, cut: &[] } });
            let (batch, chain) = &b[&at];
            self.step(NodeIn::Log { link, sub, read: LogRead::Past { index: at, batch, chain: *chain } });
        }
        assert_eq!(self.feeds(), [], "each feed fed to its end");
        feeds.len() as u64
    }
}

fn int(n: i32) -> Value {
    Value::Int(n)
}

/// One write alone: of a row, of a field, or an op, and maybe on a row not
/// there.
fn one(d: &mut Seeded) -> Ask {
    let row = format!("r{}", d.below(5));
    let row = &row[..];
    let items = |d: &mut Seeded| Value::Array((0..=d.below(3)).map(|_| int(7)).collect());
    match d.below(10) {
        0 => set(row, &[], obj(&[("n", int(1)), ("list", Value::Array(vec![int(1)]))])),
        1 => set(row, &["n"], int(5)),
        2 | 3 => remove(row, &[]),
        4 => add(row, &["n"], int(3)),
        5 => op(row, &["list"], O::Push, items(d)),
        6 => op(row, &["new"], O::Push, items(d)),
        7 => op(row, &[], O::Merge, obj(&[("n", int(2)), ("m", text("m"))])),
        8 => op(row, &["at"], O::Max, int(9)),
        _ => set(row, &[], int(4)).under("l", v(1 + d.below(3))),
    }
}

/// A copy's answer beside its first one's: the same, but that a remove of
/// nothing in a batch may have no version, once a later write has moved its
/// row, that a refused batch names no item where two are on its row, and
/// that a `fenced` names the fence as it stands, which only rises.
fn same(w: &Ask, first: &Told, copy: &Told) -> bool {
    if first == copy {
        return true;
    }
    let mut rows: Vec<Vec<u8>> = core::iter::once(w).chain(&w.more).map(Ask::rows).collect();
    if first.code != DONE {
        rows.sort();
        let twice = rows.windows(2).any(|r| r[0] == r[1]);
        let fence = |t: &Told| if t.code == FENCED { t.current } else { None };
        let bare = twice && copy.item.is_none();
        let (item, current) =
            (if bare { None } else { first.item }, if first.code == FENCED { copy.current } else { first.current });
        return (bare || fence(copy) >= fence(first)) && *copy == Told { item, current, ..first.clone() };
    }
    let (Some(a), Some(b)) = (&first.result, &copy.result) else { return false };
    let read = |b: &[u8]| match wire::Reader::new(b).value_tree().unwrap() {
        Value::Array(items) => items,
        v => panic!("a batch's list, not {v:?}"),
    };
    let (a, b) = (read(a), read(b));
    let known = |(i, (a, b)): (usize, (&Value, &Value))| {
        let gone = *b == Value::Array(vec![Value::Bytes(Vec::new())]);
        a == b || (gone && matches!(core::iter::once(w).chain(&w.more).nth(i).unwrap().what, What::Remove))
    };
    copy.version == first.version && a.len() == b.len() && a.iter().zip(&b).enumerate().all(known)
}

#[test]
fn a_write_sent_again_is_told_all_its_first_answer_said() {
    let (mut near, mut far, mut waits, mut refused, mut lists, mut results) = (0u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    for seed in 1..=60 {
        let mut d = Seeded(seed);
        // A ring of one entry, or one that holds them all.
        let mut t = T::new(if seed % 3 == 0 { 1 << 20 } else { 1 });
        t.write(&set("r0", &[], obj(&[("n", int(1)), ("list", Value::Array(vec![int(1), int(2)]))])));
        let mut kept: Vec<(Ask, u64, u64, Told)> = Vec::new();
        for _ in 0..60 {
            let w = if d.one_in(2) {
                batch(&(0..2 + d.below(4)).map(|_| one(&mut d)).collect::<Vec<_>>())
            } else {
                one(&mut d)
            };
            // A first send, or one whose first never came: its refusal is
            // logged.
            let (n, copy) = (t.next(), d.below(2));
            let a = t.send(&w, n, copy);
            if copy == 1 && d.one_in(3) {
                // Its copy comes before it commits.
                let b = t.send(&w, n, 2);
                assert!(!t.told.contains_key(&a) && !t.told.contains_key(&b), "each waits for the commit");
                t.commit(ORDERS, 0);
                t.feed();
                assert!(same(&w, &t.told[&a], &t.told[&b]), "{w:?}\n{:?}\n{:?}", t.told[&a], t.told[&b]);
                waits += 1;
            }
            t.commit(ORDERS, 0);
            let first = t.told[&a].clone();
            if first.code == DONE || copy == 1 {
                kept.push((w, n, copy + 5, first));
            }
            // A copy of one of them, the last most often.
            let k = if d.one_in(2) {
                kept.len().checked_sub(1)
            } else {
                usize::try_from(d.below(kept.len().max(1) as u64)).ok()
            };
            let Some((w, n, copy, first)) = k.and_then(|k| kept.get(k)) else { continue };
            let b = t.send(w, *n, *copy);
            let fed = t.feed();
            let copy = &t.told[&b];
            assert!(same(w, first, copy), "seed {seed}: {w:?}\nfirst {first:?}\ncopy  {copy:?}");
            (near, far) = (near + u64::from(fed == 0), far + fed);
            refused += u64::from(copy.item.is_some() || (copy.code == FENCED && copy.current.is_some()));
            lists += u64::from(copy.code == DONE && !w.more.is_empty() && copy.result.is_some());
            results += u64::from(copy.code == DONE && w.more.is_empty() && copy.result.is_some());
        }
        assert_eq!(t.node.faults(), []);
    }
    let met = [near, far, waits, refused, lists, results];
    assert!(met.iter().all(|&n| n > 100), "each way met: near, far, waits, refused, lists, results {met:?}");
}

/// A plain write's copy asks for nothing: its kept answer is all it said.
#[test]
fn a_plain_write_s_copy_reads_no_log() {
    let mut t = T::new(1);
    let writes = [set("a", &[], int(1)), set("a", &[], int(2)).guard(9), remove("b", &[])];
    let mut kept = Vec::new();
    for w in &writes {
        let n = t.next();
        let a = t.send(w, n, 1);
        t.commit(ORDERS, 0);
        kept.push((n, t.told[&a].clone()));
    }
    assert_eq!(kept.iter().map(|k| k.1.code).collect::<Vec<_>>(), [DONE, CONFLICT, DONE]);
    for (w, (n, first)) in writes.iter().zip(&kept) {
        let b = t.send(w, *n, 2);
        assert_eq!((t.told.get(&b), t.feeds()), (Some(first), vec![]), "at once, by no feed");
    }
}

/// Two peers hold an entry, so it has committed, and this copy's own disk
/// does not yet, so it has not applied it: a copy then waits for the apply.
#[test]
fn one_not_applied_yet_waits_for_its_apply() {
    let mut t = T::new(1);
    t.write(&set("a", &["n"], int(1)));
    t.write(&set("a", &[], obj(&[("n", int(1))])));
    let n = t.next();
    let w = add("a", &["n"], int(3));
    let a = t.send(&w, n, 0);
    let key = key_of(ORDERS, 0);
    let (me, term, (index, _)) = (t.peers.me_id(), t.view(key).term, t.peers.last(key));
    for p in [1, 2] {
        let from = t.peers.id(p);
        t.by_peer(p, &appended(key, (from, me, term), index, Kind::Entries, None));
    }
    let first = t.told[&a].clone();
    assert!(first.result.is_some(), "its first answer went at the commit");
    let b = t.send(&w, n, 1);
    assert_eq!((t.told.get(&b), t.feeds()), (None, vec![]), "its copy waits, and asks for nothing");
    t.durable();
    assert_eq!(t.told.get(&b), Some(&first), "and is told all at the apply");
}

/// A log whose first entry is past the write's leaves the kept answer: the
/// version, and no result.
#[test]
fn an_entry_the_log_no_longer_holds_leaves_the_kept_answer() {
    let mut t = T::new(1);
    let w = op("a", &[], O::Push, Value::Array(vec![int(1), int(2)]));
    let (n, first) = t.write(&w);
    assert_eq!(first.result, Some(common::ask::enc(&int(2))));
    t.write(&set("b", &[], int(1)));
    let b = t.send(&w, n, 1);
    let [f] = t.feeds()[..] else { panic!("one feed") };
    t.step(NodeIn::Log { link: f.link, sub: f.sub, read: LogRead::From { first: f.to, cut: &[] } });
    assert_eq!(t.told.get(&b), Some(&Told { result: None, ..first }));
    assert_eq!(t.feeds(), []);
}

/// The copies that wait for one entry are answered by one feed of it. Past
/// 4 MiB of them the next is told `retry`, and a later one is taken again.
#[test]
fn what_waits_is_bounded_and_one_feed_answers_all_of_an_entry() {
    let mut t = T::new(1);
    let w = add("a", &["n"], int(3));
    t.write(&set("a", &[], obj(&[("n", int(1))])));
    let (n, first) = t.write(&w);
    t.write(&set("b", &[], int(1)));
    let from = t.ask + 1;
    let last = loop {
        let b = t.send(&w, n, 1);
        if let Some(a) = t.told.get(&b) {
            assert_eq!(a.code, RETRY);
            break b;
        }
        assert!(b - from < 40_000, "no bound met");
    };
    assert!(last - from > 20_000, "a bound of {} copies is too small", last - from);
    assert_eq!(t.feed(), 1, "one feed for all");
    assert!((from..last).all(|b| t.told[&b] == first), "each is told what the first was");
    let b = t.send(&w, n, 1);
    t.feed();
    assert_eq!(t.told[&b], first, "the room is free again");
}
