//! A row's ttl and its expiry (spec/SURFACE.md 5.13, "The tests, written
//! before the code", L1 to L14), through the door, on a leader and a
//! follower that applies the leader's batches from their bytes:
//!
//! - L1: a set with a ttl logs its end, W + ttl, and a follower holds it;
//! - L2: a row goes at the first seal past its end, by an expiry in the
//!   slot leader's own stream, with reason `ttl`;
//! - L3: what moves an end, at the log end and once applied;
//! - L4: before the term's first seal, what needs W is `retry`;
//! - L5: a gain builds the table of ends, a loss drops it, a drop builds
//!   it again;
//! - L6: a batch put back puts back the end it moved;
//! - L7: 100,000 rows that end go over several seals by the cap;
//! - L8: `touch`;
//! - L9: the `expired` guard;
//! - L10: `field-ttl`;
//! - L11: a key in the overlay keeps its end when it moves to its place;
//! - L12: the heap's bound;
//! - L13: a seeded run against a plain model;
//! - L14: a group whose rows have no end holds no table byte;
//! - and each of the step's markers, switched off in a copy of this binary,
//!   turns its tests red.
//!
//! Every ask is in stream 1, numbered from 1 by the bench, with the
//! number before it 0, so no gap is ever met.

extern crate alloc;

use alloc::collections::{BTreeMap, BTreeSet};

use kernel::judge::{ABSENT_ROW, CONFLICT, FIELD_TTL, LEFT_OUT, TOO_LARGE};
use kernel::{CallAsk, Input, Reply};
#[cfg(feature = "switch")]
use rule::copy::bites;
use wire::change::{put_steps, Step};
use wire::code::RETRY;
use wire::edit::{set_at, Edit};
use wire::hand::Outcome;
use wire::record::{Body, Reason, HEAD_MOST};
use wire::value::Value;
use wire::{Keys, Reader};

mod common;
use common::ask::{add, batch, enc, obj, op, remove, set, touch, v, Ask, G, O, P};
use common::bench::{hand_in, head, Bench, Said};
use common::draw::Seeded;

/// A sealed batch's cap (`links.4`).
const CAP: u64 = 1 << 20;
/// What an empty batch takes in.
const ROOM_MOST: u64 = CAP - wire::batch::EMPTY as u64;
/// A record's most past its body (`batch.rs`).
const RECORD_MOST: u64 = HEAD_MOST + 3;

/// The key of row `["p", row]`.
fn key(row: &str) -> Vec<u8> {
    common::ask::key(P, row)
}

/// One record of a batch, as a test reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Rec {
    seq: u64,
    stream: u64,
    number: u64,
    floor: u64,
    key: Vec<u8>,
    path: Vec<String>,
    value: Option<Vec<u8>>,
    end: Option<u64>,
    reason: Option<Reason>,
}

/// A batch's change records, read strictly.
fn records(data: &[u8]) -> Vec<Rec> {
    let mut keys = Keys::new();
    let batch = wire::batch::read(data, &mut keys).expect("a sealed batch reads strictly");
    let mut out = Vec::new();
    for rec in batch.records() {
        if let Body::Change { numbers, change } = rec.body {
            let path = change
                .path()
                .map(|s| match s {
                    Step::Text(t) => t.to_string(),
                    Step::Number(n) => n.to_string(),
                })
                .collect();
            out.push(Rec {
                seq: rec.seq,
                stream: numbers.stream,
                number: numbers.number,
                floor: numbers.floor,
                key: change.rows().bytes().to_vec(),
                path,
                value: change.value().map(<[u8]>::to_vec),
                end: rec.expiry(),
                reason: rec.reason(),
            });
        }
    }
    out
}

/// A leader and a follower, the follower applying the leader's batches
/// from their bytes; their roles swap at a switch.
struct T {
    on: [Bench; 2],
    /// Which copy leads.
    lead: usize,
}

impl T {
    fn new() -> T {
        T { on: [Bench::lead(1), Bench::follower()], lead: 0 }
    }

    fn leader(&mut self) -> &mut Bench {
        &mut self.on[self.lead]
    }

    fn asks(&mut self, asks: &[Ask]) -> Vec<u64> {
        self.leader().asks(asks)
    }

    fn ask(&mut self, a: Ask) -> u64 {
        self.leader().ask(a)
    }

    /// The answer to ask `number`: given in the last step, or waiting on a
    /// record not yet committed.
    fn answer(&self, number: u64) -> Said {
        self.on[self.lead].answer(number)
    }

    fn code(&self, number: u64) -> u8 {
        self.answer(number).code
    }

    /// The code of each answer on link 9, the calls', to call `ask`: those
    /// of the last step, then those that wait.
    fn codes(&self, ask: u64) -> Vec<u8> {
        let l = &self.on[self.lead];
        let all = l.now().into_iter().chain(l.waiting());
        all.filter(|a| (a.link, a.ask) == (9, ask)).map(|a| a.code).collect()
    }

    /// A seal at `clock`, the batch given its place at once: its bytes,
    /// if it held records.
    fn seal(&mut self, clock: u64) -> Option<Vec<u8>> {
        let l = self.leader();
        let data = l.at(clock).seal();
        if data.is_empty() {
            return None;
        }
        l.place();
        let entry = l.log.last()?.clone();
        self.on[1 - self.lead].log.push(entry);
        Some(data)
    }

    /// The oldest `k` batches committed and applied on both copies.
    fn apply(&mut self, k: usize) {
        let due: Vec<u64> = self.leader().unapplied().iter().take(k).map(|e| e.0).collect();
        for index in due {
            self.leader().commit(index);
            for j in &mut self.on {
                j.apply(index);
            }
        }
    }

    fn apply_all(&mut self) {
        self.apply(usize::MAX);
    }

    /// A seal at `clock` and every batch applied: the batch's records.
    fn through(&mut self, clock: u64) -> Vec<Rec> {
        let data = self.seal(clock);
        self.apply_all();
        data.map(|d| records(&d)).unwrap_or_default()
    }

    /// The leader loses its term and the other copy gains the next, with
    /// every batch not yet applied as its tail.
    fn switch(&mut self) {
        let l = self.leader();
        let (term, next) = (l.term.unwrap() + 1, l.next);
        l.lose();
        self.lead = 1 - self.lead;
        let n = self.leader();
        n.next = next;
        n.gain(term);
    }

    fn ends(&self, i: usize, row: &str) -> Option<(u64, u64)> {
        self.on[i].g.ends(&self.on[i].c, &key(row))
    }

    /// The leader's end at the log end of `row`, 0 for none.
    fn end_at_end(&self, row: &str) -> u64 {
        self.ends(self.lead, row).map_or(0, |e| e.1)
    }

    /// Copy `i`'s applied rows.
    fn rows(&self, i: usize) -> BTreeMap<Vec<u8>, Vec<u8>> {
        let mut out = BTreeMap::new();
        self.on[i].g.rows(&self.on[i].c, &mut |k, _, b| {
            out.insert(k.to_vec(), b.to_vec());
        });
        out
    }

    /// Copy `i`'s applied ends, by row.
    fn applied_ends(&self, i: usize) -> BTreeMap<Vec<u8>, u64> {
        self.rows(i)
            .keys()
            .filter_map(|k| {
                let e = self.on[i].g.ends(&self.on[i].c, k).unwrap().0;
                (e != 0).then(|| (k.clone(), e))
            })
            .collect()
    }

    fn value(&self, i: usize, row: &str) -> Option<Vec<u8>> {
        self.on[i].value(row)
    }

    /// The row number of `row` on copy `i`, read once a take makes the
    /// reads see it.
    fn place(&mut self, i: usize, row: &str) -> u32 {
        let j = &mut self.on[i];
        j.step(Input::Take);
        j.g.read_row(&j.c, &key(row), &mut Vec::new()).expect("the row is there").0
    }
}

/// The most bytes a whole-row set of `row` to bytes can hold while its
/// record's most, as the door reckons it, stays `under` bytes below an
/// empty batch's room.
fn filling(row: &str, under: u64) -> usize {
    // The change: the row key, the path's count, then the value: its tag,
    // its length's varint and its bytes.
    let room = ROOM_MOST - under - RECORD_MOST - u64::try_from(key(row).len()).unwrap() - 1;
    let mut n = room - 1;
    while 1 + u64::from(wire::num::varint_len(n)) + n > room {
        n -= 1;
    }
    let size = usize::try_from(n).unwrap();
    assert_eq!(
        u64::try_from(enc(&Value::Bytes(vec![0; size])).len()).unwrap(),
        1 + u64::from(wire::num::varint_len(n)) + n
    );
    size
}

/// L1: a set with ttl 1,000 judged after a seal stamped 5,000 logs field
/// 12 = 6,000, and a follower applying the bytes holds the same end.
#[test]
fn l1_a_ttl_becomes_an_end_from_the_last_seal() {
    let mut t = T::new();
    assert!(t.seal(5_000).is_none(), "an empty seal seals nothing");
    let n = t.ask(set("x", &[], obj(&[("a", Value::Int(1))])).ttl(1_000));
    assert_eq!(t.code(n), 0);
    assert_eq!(t.end_at_end("x"), 6_000, "the end at the log end, before the seal");
    let recs = t.through(5_100);
    assert_eq!(recs.len(), 1);
    assert_eq!(recs[0].end, Some(6_000), "field 12 is W + ttl, W the last seal's time");
    assert_eq!(t.ends(0, "x"), Some((6_000, 6_000)), "the leader's");
    assert_eq!(t.ends(1, "x"), Some((6_000, 6_000)), "the follower's, from the bytes");
}

/// L1, W never goes back in a term (7.2 item 29): an empty seal at 10,000
/// sets W, and a later seal whose clock went back to 6,000 stamps its
/// batch as `writer-time.3` says, the larger of the clock and the log's
/// last time, and leaves W at 10,000, so a ttl judged after it ends from
/// 10,000.
#[test]
fn l1_w_never_goes_back() {
    let mut t = T::new();
    t.seal(1_000);
    t.ask(set("x", &[], Value::Int(1)));
    t.through(1_100);
    assert!(t.seal(10_000).is_none(), "an empty seal");
    assert_eq!(t.on[0].g.expiry().0, Some(10_000));
    t.ask(set("y", &[], Value::Int(1)).ttl(500));
    assert_eq!(t.end_at_end("y"), 10_500);
    let data = t.seal(6_000).expect("y's set");
    let mut keys = Keys::new();
    let stamp = wire::batch::read(&data, &mut keys).unwrap().head().time;
    assert_eq!(stamp, 6_000, "the stamp is writer-time.3's, as before");
    assert_eq!(t.on[0].g.expiry().0, Some(10_000), "W does not go back");
    t.ask(set("z", &[], Value::Int(1)).ttl(500));
    assert_eq!(t.end_at_end("z"), 10_500, "an end from W, 10,000");
    assert_eq!(t.through(7_000).len(), 1, "z's set, and no expiry");
    assert_eq!(t.on[0].g.expiry().0, Some(10_000));
    assert!(t.seal(10_500).is_none(), "neither end has passed");
    let recs = t.through(10_501);
    assert_eq!(recs.iter().map(|r| r.key.clone()).collect::<BTreeSet<_>>(), [key("y"), key("z")].into());
    assert_eq!(t.on[0].g.expiry().0, Some(10_501));
}

/// L2: at a seal stamped 6,000 nothing goes; at 6,001 one kind 3 record in
/// the slot leader's stream, number and floor its slot sequence, reason
/// `ttl`; both copies' rows are the same after its apply.
#[test]
fn l2_a_row_goes_at_the_first_seal_past_its_end() {
    let mut t = T::new();
    t.seal(5_000);
    t.asks(&[set("x", &[], Value::Int(1)).ttl(1_000), set("y", &[], Value::Int(2))]);
    t.through(5_000);
    assert!(t.seal(6_000).is_none(), "an end equal to now stays");
    let data = t.seal(6_001).expect("the expiry is sealed");
    let recs = records(&data);
    assert_eq!(recs.len(), 1, "one expiry");
    let r = &recs[0];
    assert_eq!(r.key, key("x"));
    assert_eq!((r.stream, r.number, r.floor), (0, r.seq, r.seq), "the slot leader's own stream");
    assert_eq!(r.reason, Some(Reason::Ttl));
    assert_eq!((r.path.len(), r.value.as_ref()), (0, None), "a whole remove");
    assert_eq!(t.end_at_end("x"), 0, "gone at the log end");
    // The slot leader's stream notes the expiry at the log end, done with
    // its version, as every copy's apply notes it.
    let done = Some(v(r.seq));
    let mut noted = Vec::new();
    t.on[0].g.log_end(&t.on[0].c, &mut |e| match e {
        kernel::EndItem::Mark { stream: 0, mark, .. } => noted.push((mark, None)),
        kernel::EndItem::Kept { stream: 0, number, code, version, .. } => noted.push((number, Some((code, version)))),
        _ => {}
    });
    assert_eq!(noted, [(r.seq, None), (r.seq, Some((0, done)))], "noted at the log end");
    t.apply_all();
    for i in 0..2 {
        let mut noted = Vec::new();
        t.on[i].g.table(&mut |e| match e {
            kernel::TableItem::Mark { stream: 0, mark, .. } => noted.push((mark, None)),
            kernel::TableItem::Kept { stream: 0, number, code, version, .. } => {
                noted.push((number, Some((code, version))))
            }
            _ => {}
        });
        assert_eq!(noted, [(r.seq, None), (r.seq, Some((0, done)))], "copy {i}'s, applied");
    }
    assert_eq!(t.rows(0), t.rows(1), "the leader's rows and the follower's");
    assert_eq!(t.value(0, "x"), None);
    assert_eq!(t.value(0, "y"), Some(enc(&Value::Int(2))));
    assert!(t.seal(7_000).is_none(), "it went once");
}

/// L3: what moves an end (pick 6), each judged at the log end, then
/// applied on both copies.
#[test]
fn l3_what_moves_an_end() {
    let mut t = T::new();
    t.seal(1_000);
    let row = obj(&[("a", Value::Int(1))]);
    // A set with a ttl.
    t.ask(set("x", &[], row.clone()).ttl(500));
    assert_eq!(t.end_at_end("x"), 1_500);
    t.through(1_100);
    assert_eq!((t.ends(0, "x"), t.ends(1, "x")), (Some((1_500, 1_500)), Some((1_500, 1_500))));
    // A plain set clears it.
    t.ask(set("x", &[], row.clone()));
    assert_eq!(t.end_at_end("x"), 0, "a plain set clears the end at the log end");
    t.through(1_200);
    assert_eq!((t.ends(0, "x"), t.ends(1, "x")), (Some((0, 0)), Some((0, 0))));
    // A new ttl moves it; a field write keeps it.
    t.ask(set("x", &[], row.clone()).ttl(1_000));
    assert_eq!(t.end_at_end("x"), 2_200);
    t.through(1_300);
    t.ask(set("x", &["b"], Value::Int(2)));
    assert_eq!(t.end_at_end("x"), 2_200, "a field write keeps the end");
    t.through(1_400);
    assert_eq!((t.ends(0, "x"), t.ends(1, "x")), (Some((2_200, 2_200)), Some((2_200, 2_200))));
    // A remove drops it.
    t.ask(remove("x", &[]));
    assert_eq!(t.end_at_end("x"), 0);
    t.through(1_500);
    assert_eq!((t.ends(0, "x"), t.ends(1, "x")), (Some((0, 0)), Some((0, 0))));
    // A whole-row op with a ttl sets the end it carries; one without clears.
    t.ask(set("n", &[], Value::Int(1)));
    t.through(1_600);
    t.ask(add("n", &[], Value::Int(5)).ttl(300));
    assert_eq!(t.end_at_end("n"), 1_900, "a whole-row op with a ttl");
    t.through(1_700);
    assert_eq!((t.ends(0, "n"), t.ends(1, "n")), (Some((1_900, 1_900)), Some((1_900, 1_900))));
    assert_eq!(t.value(1, "n"), t.value(0, "n"));
    t.ask(add("n", &[], Value::Int(5)));
    assert_eq!(t.end_at_end("n"), 0, "a whole-row op without one");
    t.through(1_800);
    assert_eq!((t.ends(0, "n"), t.ends(1, "n")), (Some((0, 0)), Some((0, 0))));
    assert_eq!(t.on[0].g.expiry().2, 0, "no table entry is left");
}

/// L4: a ttl write, a touch and an `expired` guard on a row with an end,
/// before the term's first seal, are `retry`; after an empty seal they are
/// judged.
#[test]
fn l4_before_the_terms_first_seal_what_needs_w_is_retry() {
    let mut t = T::new();
    t.seal(1_000);
    t.ask(set("x", &[], Value::Int(1)).ttl(10_000));
    t.through(1_100);
    t.switch();
    assert_eq!(t.on[t.lead].g.expiry().0, None, "no W before the term's first seal");
    let a = t.ask(set("y", &[], Value::Int(2)).ttl(100));
    assert_eq!(t.code(a), RETRY, "a set with a ttl");
    let b = t.ask(touch("x", 100));
    assert_eq!(t.code(b), RETRY, "a touch");
    // A row not there, and a row with no end: an `expired` guard on them
    // needs no W.
    let c = t.ask(set("y", &[], Value::Int(3)).guard(G::Expired));
    assert_eq!(t.code(c), 0);
    let d = t.ask(set("y", &[], Value::Int(4)).guard(G::Expired));
    assert_eq!(t.code(d), CONFLICT, "y has no end");
    let g = t.ask(set("x", &[], Value::Int(3)).guard(G::Expired));
    assert_eq!(t.code(g), RETRY, "a row with an end");
    assert!(t.seal(1_200).is_some());
    assert_eq!(t.on[t.lead].g.expiry().0, Some(1_200));
    let a = t.ask(set("y", &[], Value::Int(2)).ttl(100));
    assert_eq!(t.code(a), 0);
    let b = t.ask(touch("x", 100));
    assert_eq!(t.code(b), 0);
    let g = t.ask(set("x", &[], Value::Int(3)).guard(G::Expired));
    assert_eq!(t.code(g), CONFLICT, "judged: its end has not passed");
}

/// L5: a gain builds the table of ends from the applied rows and the log
/// tail, and its rows go at the right seal; a loss drops it; a drop
/// builds it again.
#[test]
fn l5_a_gain_builds_the_table_a_loss_drops_it_a_drop_builds_it_again() {
    let mut t = T::new();
    t.seal(1_000);
    t.ask(set("a", &[], Value::Int(1)).ttl(500));
    t.through(1_100);
    t.ask(set("b", &[], Value::Int(2)).ttl(1_000));
    t.seal(1_200).expect("b's set, not applied");
    t.switch();
    let (l, f) = (t.lead, 1 - t.lead);
    assert_eq!(t.on[f].g.expiry(), (None, 0, 1, 0), "the loss drops the heap and W; the table stays");
    assert_eq!(t.ends(l, "a"), Some((1_500, 1_500)), "from the applied rows");
    assert_eq!(t.ends(l, "b"), Some((0, 2_100)), "from the log tail");
    let (_, pairs, _, live) = t.on[l].g.expiry();
    assert_eq!((pairs, live), (2, 2));
    let recs = t.through(1_600);
    assert_eq!(recs.iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [key("a")], "a goes, b stays");
    let recs = t.through(2_101);
    assert_eq!(recs.iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [key("b")]);
    assert_eq!(t.rows(0), t.rows(1));
    // A drop: c's end moves past a seal, and the batch is dropped.
    t.ask(set("c", &[], Value::Int(3)).ttl(100));
    t.through(2_200);
    t.ask(set("c", &[], Value::Int(3)).ttl(10_000));
    let l = t.leader();
    assert!(!l.at(2_400).seal().is_empty(), "the pair of c's old end is passed over");
    l.drop_batch(None);
    assert_eq!(t.end_at_end("c"), 2_201, "c's end at the log end is its applied one again");
    let recs = t.through(2_500);
    assert_eq!(recs.iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [key("c")], "built again: c goes");
}

/// L5, the tail's fold: a gain folds each whole-row set its tail holds
/// into the end at the log end, on a row with a place and on a key in the
/// overlay, so the new leader's first seals expire what the log end says,
/// before the tail is applied.
#[test]
fn l5_a_gain_folds_the_ends_its_tail_moves() {
    let mut t = T::new();
    t.seal(1_000);
    t.asks(&[set("a", &[], Value::Int(1)).ttl(500), set("b", &[], Value::Int(1)).ttl(500)]);
    t.through(1_100);
    // (a) a row with a place, set again with a later ttl, and (b) one set
    // again with none, each sealed and not applied; (c) a new key set with
    // a ttl and then plainly, and (d) one set plainly and then with a ttl,
    // both in the overlay.
    t.asks(&[
        set("a", &[], Value::Int(2)).ttl(10_000),
        set("b", &[], Value::Int(2)),
        set("c", &[], Value::Int(1)).ttl(400),
        set("d", &[], Value::Int(1)),
    ]);
    t.seal(1_200).expect("the first sets");
    t.asks(&[set("c", &[], Value::Int(2)), set("d", &[], Value::Int(2)).ttl(300)]);
    t.seal(1_300).expect("the second sets");
    t.switch();
    let l = t.lead;
    assert_eq!(t.ends(l, "a"), Some((1_500, 11_100)), "(a) the tail's later end");
    assert_eq!(t.ends(l, "b"), Some((1_500, 0)), "(b) the tail's plain set clears it");
    assert_eq!(t.ends(l, "c"), Some((0, 0)), "(c) the plain set after the ttl");
    assert_eq!(t.ends(l, "d"), Some((0, 1_500)), "(d) the ttl after the plain set");
    assert_eq!(t.on[l].g.expiry().3, 2, "two live ends: a's and d's");
    // The new leader's first seal comes before the tail is applied: only d
    // has passed its end at the log end.
    let data = t.seal(1_600).expect("d's expiry");
    let gone: Vec<Vec<u8>> = records(&data).into_iter().filter(|r| r.reason.is_some()).map(|r| r.key).collect();
    assert_eq!(gone, [key("d")], "a, b and c stay");
    t.apply_all();
    assert_eq!(t.rows(0), t.rows(1));
    for (row, value) in [("a", Some(2)), ("b", Some(2)), ("c", Some(2)), ("d", None)] {
        assert_eq!(t.value(l, row), value.map(|x| enc(&Value::Int(x))), "{row}");
    }
    assert!(t.seal(11_100).is_none(), "a's end, 11,100, has not passed");
    let recs = t.through(11_101);
    assert_eq!(recs.iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [key("a")]);
    assert_eq!(t.rows(0), t.rows(1));
    assert_eq!(t.on[l].g.expiry().3, 0);
}

/// L6: a batch whose later item is refused puts back the end its earlier
/// item moved, at the log end and in the heap's reading.
#[test]
fn l6_a_batch_put_back_puts_back_the_end() {
    let mut t = T::new();
    t.seal(1_000);
    t.ask(set("a", &[], Value::Int(1)).ttl(500));
    t.through(1_100);
    let live = t.on[0].g.expiry().3;
    let n =
        t.ask(batch(&[set("a", &[], Value::Int(2)).ttl(9_000), set("a", &[], Value::Int(3)).guard(G::Version(99))]));
    assert_eq!(t.code(n), CONFLICT);
    assert_eq!(t.end_at_end("a"), 1_500, "the end put back");
    assert_eq!(t.on[0].g.expiry().3, live, "the live ends too");
    let recs = t.through(1_600);
    assert_eq!(recs.iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [key("a")], "a goes at its old end");
}

/// L7: 100,000 rows that end go over several seals by the cap, each once,
/// in order of their ends; no batch passes 1 MiB.
#[test]
fn l7_many_ends_go_over_several_seals_by_the_cap() {
    let mut t = T::new();
    let mut order: BTreeMap<Vec<u8>, u64> = BTreeMap::new();
    for chunk in 0..10u64 {
        t.seal(1_000 + chunk);
        let names: Vec<String> = (0..10_000).map(|i| format!("r{}", chunk * 10_000 + i)).collect();
        let asks: Vec<Ask> = names.iter().map(|n| set(n, &[], Value::Int(1)).ttl(100)).collect();
        order.extend(names.iter().map(|n| (key(n), 1_100 + chunk)));
        t.asks(&asks);
        assert_eq!(t.leader().fx.full, None, "10,000 small sets fit a batch");
        t.through(1_000 + chunk);
    }
    let mut gone: Vec<Vec<u8>> = Vec::new();
    let mut seals = 0;
    while let Some(data) = t.seal(5_000) {
        assert!(u64::try_from(data.len()).unwrap() <= CAP, "a batch of {} bytes", data.len());
        seals += 1;
        gone.extend(records(&data).into_iter().map(|r| r.key));
    }
    t.apply_all();
    assert!(seals >= 2, "{seals} seals");
    assert_eq!(gone.len(), 100_000);
    assert_eq!(gone.iter().collect::<BTreeSet<_>>().len(), 100_000, "each once");
    let ends: Vec<u64> = gone.iter().map(|k| order[k]).collect();
    assert!(ends.windows(2).all(|w| w[0] <= w[1]), "in order of their ends");
    assert!(t.rows(0).is_empty() && t.rows(1).is_empty());
}

/// A call on `["p", "h"]` taken, the first of its writer's (stream 4 +
/// `number`, so it waits on no other call that runs): its take record
/// goes into the open batch.
fn call(t: &mut T, number: u64) {
    let rows = key("h");
    let steps = Reader::new(&rows).steps().unwrap();
    let reply = Reply { link: 9, tag: 4, ask: 70 + number, session: 9 };
    let call = CallAsk { reply, stream: 4 + number, number: 1, floor: 0, copy: 0, before: 0, rows: steps };
    t.leader().step(Input::Call(call));
}

/// A hand-in for the call `number` of `writes`, numbered 1 up in its run,
/// taken `whole` or not: the codes its writes are answered, given at once
/// or waiting, and where the door stopped, if it did.
fn handed(t: &mut T, number: u64, whole: bool, writes: &[Ask]) -> (Vec<u8>, Option<u32>) {
    t.leader().step(Input::HandIn(&hand_in(&head((9, 70 + number)), Outcome::Goes, whole, writes)));
    (t.codes(70 + number), t.leader().fx.full)
}

/// A whole-row set of `row` with a ttl of 100, its record's most with the
/// ttl's bytes `under` bytes below an empty batch's room, past it when
/// `under` is below 11 (`filling`'s most has no ttl).
fn ttl_set(row: &str, under: u64) -> Ask {
    set(row, &[], Value::Bytes(vec![0; filling(row, under)])).ttl(100)
}

/// L7, a ttl's bytes at the cap (pick 8): a record with a ttl holds up to
/// 11 bytes more than the same write's most without one ([`ttl_set`]).
/// Here a single write, one byte past the room and at it.
#[test]
fn l7_a_single_writes_ttl_is_reckoned_at_the_cap() {
    let mut t = T::new();
    t.seal(1_000);
    let n = t.ask(ttl_set("big", 10));
    assert_eq!(t.code(n), TOO_LARGE, "a ttl's 11 bytes past the room");
    let n = t.ask(ttl_set("big", 11));
    assert_eq!(t.code(n), 0, "a ttl's 11 bytes at the room");
    let data = t.seal(1_100).expect("the set");
    assert!(u64::try_from(data.len()).unwrap() <= CAP, "a batch of {} bytes", data.len());
    assert_eq!(records(&data)[0].end, Some(1_100));
}

/// L7, a ttl's bytes at the cap: a batch's item, the batch reckoned whole
/// with its small item.
#[test]
fn l7_a_batch_items_ttl_is_reckoned_at_the_cap() {
    let mut t = T::new();
    t.seal(1_000);
    let small = set("s", &[], Value::Int(1));
    let room = RECORD_MOST + u64::try_from(key("s").len() + 1 + enc(&Value::Int(1)).len()).unwrap();
    let n = t.ask(batch(&[ttl_set("big", room + 10), small.clone()]));
    assert_eq!(t.code(n), TOO_LARGE, "a batch whose item's ttl takes it past the room");
    let n = t.ask(batch(&[ttl_set("big", room + 11), small]));
    assert_eq!(t.code(n), 0, "a batch whose item's ttl takes it to the room");
    let data = t.seal(1_100).expect("the batch");
    assert!(u64::try_from(data.len()).unwrap() <= CAP, "a batch of {} bytes", data.len());
}

/// L7, a ttl's bytes at the cap: a hand-in's change, into an empty batch,
/// taken whole and not. Past the room it is too large, as a single write
/// is; at the room, taken.
#[test]
fn l7_a_hand_ins_ttl_is_reckoned_at_the_cap() {
    let mut t = T::new();
    t.seal(1_000);
    let cases = [(1, true, 10, TOO_LARGE), (2, false, 10, TOO_LARGE), (3, true, 11, 0), (4, false, 11, 0)];
    for (number, whole, under, want) in cases {
        let ctx = format!("{under} below the room, whole: {whole}");
        call(&mut t, number);
        t.through(1_100);
        let w = t.on[t.lead].g.expiry().0.unwrap();
        let (codes, full) = handed(&mut t, number, whole, &[ttl_set("big", under)]);
        assert_eq!((codes.as_slice(), full), (&[want][..], None), "{ctx}");
        let data = t.seal(1_200);
        if want == 0 {
            let data = data.expect("the hand-in's set");
            assert!(u64::try_from(data.len()).unwrap() <= CAP, "{ctx}: a batch of {} bytes", data.len());
            assert_eq!(records(&data)[0].end, Some(w + 100), "{ctx}");
        } else {
            assert_eq!(data, None, "{ctx}: nothing logged");
        }
        t.apply_all();
    }
}

/// L8: `touch` resets the end and keeps the value at the log end and the
/// row's place; a row not there is `absent-row`; with no ttl it is left
/// out; with a guard it is judged; one whose record passes an empty batch
/// is `too-large`.
#[test]
fn l8_touch() {
    let mut t = T::new();
    t.seal(1_000);
    t.ask(set("x", &[], obj(&[("a", Value::Int(1))])).ttl(1_000));
    t.through(1_100);
    let place = t.place(0, "x");
    // A field write judged and not applied: the touch takes the value at
    // the log end.
    t.ask(set("x", &["b"], Value::Int(2)));
    t.seal(1_150);
    let n = t.ask(touch("x", 5_000));
    assert_eq!(t.code(n), 0);
    let version = t.answer(n).version.unwrap();
    assert_eq!(t.end_at_end("x"), 6_150);
    t.through(1_200);
    let want = enc(&obj(&[("a", Value::Int(1)), ("b", Value::Int(2))]));
    assert_eq!((t.value(0, "x"), t.value(1, "x")), (Some(want.clone()), Some(want)));
    assert_eq!((t.ends(0, "x"), t.ends(1, "x")), (Some((6_150, 6_150)), Some((6_150, 6_150))));
    assert_eq!(t.place(0, "x"), place, "the row keeps its place");
    let a = t.ask(touch("nope", 100));
    assert_eq!(t.code(a), ABSENT_ROW);
    let b = t.ask(touch("x", 0));
    assert_eq!(t.code(b), LEFT_OUT, "a touch with no ttl");
    let c = t.ask(touch("x", 100).guard(G::Version(version + 7)));
    assert_eq!(t.code(c), CONFLICT);
    let d = t.ask(touch("x", 100).guard(G::Version(version)));
    assert_eq!(t.code(d), 0);
    t.through(1_300);
    assert_eq!(t.ends(1, "x"), Some((1_300, 1_300)));
    // A row whose set fits an empty batch, and whose touch does not.
    t.ask(set("big", &[], Value::Bytes(vec![0; filling("big", 5)])));
    let recs = t.through(1_400);
    assert_eq!(recs.len(), 1, "the set fits");
    let e = t.ask(touch("big", 100));
    assert_eq!(t.code(e), TOO_LARGE);
}

/// L8, the fit: a touch whose record fits an empty batch but not what is
/// left of one that holds records is `retry`, and the batch sealed stays
/// under the cap; sent again into the next batch, it is taken.
#[test]
fn l8_a_touch_that_does_not_fit_what_is_left_is_retry() {
    let mut t = T::new();
    t.seal(1_000);
    t.ask(set("big", &[], Value::Bytes(vec![0; filling("big", 64)])));
    assert_eq!(t.through(1_100).len(), 1, "the set fits an empty batch");
    let s = t.ask(set("s", &[], Value::Bytes(vec![1; 1_000])));
    assert_eq!(t.code(s), 0);
    let n = t.ask(touch("big", 100));
    assert_eq!(t.code(n), RETRY, "the touch does not fit what is left");
    assert_eq!(t.end_at_end("big"), 0, "a touch refused moves no end");
    let data = t.seal(1_200).expect("s's set");
    assert!(u64::try_from(data.len()).unwrap() <= CAP, "a batch of {} bytes", data.len());
    assert_eq!(records(&data).iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [key("s")]);
    let n = t.ask(touch("big", 100));
    assert_eq!(t.code(n), 0, "an empty batch takes it");
    let data = t.seal(1_300).expect("the touch");
    assert!(u64::try_from(data.len()).unwrap() <= CAP, "a batch of {} bytes", data.len());
    let recs = records(&data);
    assert_eq!((recs.len(), recs[0].end), (1, Some(1_300)));
    t.apply_all();
    assert_eq!((t.ends(0, "big"), t.ends(1, "big")), (Some((1_300, 1_300)), Some((1_300, 1_300))));
}

/// L9: the `expired` guard, judged on the row's end at the log end.
#[test]
fn l9_the_expired_guard() {
    let mut t = T::new();
    t.seal(1_000);
    t.asks(&[
        set("y", &[], obj(&[("a", Value::Int(1))])),
        set("z", &[], obj(&[("a", Value::Int(1))])).ttl(100),
        set("q", &[], Value::Int(1)).ttl(100),
        set("e", &[], obj(&[("a", Value::Int(1))])).ttl(200),
    ]);
    t.through(1_050);
    // A row not there passes.
    let a = t.ask(set("w", &[], Value::Int(1)).guard(G::Expired));
    assert_eq!(t.code(a), 0);
    // A row with no end, or an end not passed: `conflict` with its version.
    let y = t.ends(0, "y");
    assert_eq!(y, Some((0, 0)));
    let b = t.ask(set("y", &[], Value::Int(1)).guard(G::Expired));
    assert_eq!(t.code(b), CONFLICT);
    assert!(t.answer(b).current.is_some());
    let c = t.ask(set("z", &[], Value::Int(1)).guard(G::Expired));
    assert_eq!(t.code(c), CONFLICT, "1,100 is not below 1,050");
    // On a field write it reads the row, not the field.
    let d = t.ask(set("y", &["q"], Value::Int(1)).guard(G::Expired));
    assert_eq!(t.code(d), CONFLICT, "a field missing on a row with no end");
    // The end at the log end, not the applied one: q's moves far, judged.
    t.ask(set("q", &[], Value::Int(2)).ttl(10_000));
    t.seal(1_200);
    let f = t.ask(set("q", &[], Value::Int(3)).guard(G::Expired));
    assert_eq!(t.code(f), CONFLICT, "q's applied end has passed; its end at the log end has not");
    // An end equal to W has not passed.
    assert_eq!(t.end_at_end("e"), 1_200);
    let g = t.ask(set("e", &[], Value::Int(3)).guard(G::Expired));
    assert_eq!(t.code(g), CONFLICT, "1,200 is not below 1,200");
    t.through(1_200);
    // An end passed whose expiry waits on the cap passes: e's expiry does
    // not fit a batch a large set has filled (z went at 1,200).
    t.ask(set("big", &[], Value::Bytes(vec![0; filling("big", 0)])));
    let recs = t.through(1_300);
    assert_eq!(recs.len(), 1, "e's expiry waits");
    assert_eq!(t.end_at_end("e"), 1_200, "below W, 1,300");
    let h = t.ask(set("e", &["b"], Value::Int(2)).guard(G::Expired));
    assert_eq!(t.code(h), 0, "an end passed, its expiry waiting");
}

/// L10: a ttl on a field write, a field batch item, a merge and a
/// handler's field change is refused `field-ttl`, logged on a resend.
#[test]
fn l10_a_ttl_on_a_field_is_refused() {
    let mut t = T::new();
    t.seal(1_000);
    t.ask(set("x", &[], obj(&[("a", Value::Int(1))])));
    t.through(1_100);
    let n = t.ask(set("x", &["a"], Value::Int(2)).ttl(100));
    assert_eq!(t.code(n), FIELD_TTL);
    assert_eq!(t.on[0].count(), 0, "a first send's refusal leaves no record");
    let again = t.ask(set("x", &["a"], Value::Int(2)).ttl(100).again(n, 1));
    assert_eq!(t.code(again), FIELD_TTL);
    assert_eq!(t.on[0].count(), 1, "a resend's is logged");
    let b = t.ask(batch(&[set("y", &[], Value::Int(1)), set("x", &["b"], Value::Int(2)).ttl(100)]));
    assert_eq!(t.code(b), FIELD_TTL);
    let m = t.ask(op("x", &[], O::Merge, obj(&[("c", Value::Int(3))])).ttl(100));
    assert_eq!(t.code(m), FIELD_TTL, "a merge on a row there");
    let m = t.ask(op("new", &[], O::Merge, obj(&[("c", Value::Int(3))])).ttl(100));
    assert_eq!(t.code(m), FIELD_TTL, "a merge on a row not there");
    let m = t.ask(op("x", &["f"], O::Merge, obj(&[("c", Value::Int(3))])).ttl(100));
    assert_eq!(t.code(m), FIELD_TTL, "a merge on a field, which is left out with no ttl");
    let m = t.ask(op("x", &["f"], O::Merge, obj(&[("c", Value::Int(3))])));
    assert_eq!(t.code(m), LEFT_OUT, "a merge on a field with no ttl");
    // A handler's field change.
    let rows = key("x");
    let steps = Reader::new(&rows).steps().unwrap();
    let reply = Reply { link: 9, tag: 4, ask: 77, session: 9 };
    let call = CallAsk { reply, stream: 5, number: 1, floor: 0, copy: 0, before: 0, rows: steps };
    t.leader().step(Input::Call(call));
    let change = set("x", &["a"], Value::Int(4)).ttl(100);
    t.leader().step(Input::HandIn(&hand_in(&head((9, 77)), Outcome::Goes, false, &[change])));
    assert_eq!(t.codes(77), [FIELD_TTL], "the handler's field change");
}

/// L11: a key in the overlay set with a ttl keeps its end and goes at the
/// right seal, before its first apply moves it to a place and after.
#[test]
fn l11_a_key_in_the_overlay_keeps_its_end() {
    let mut t = T::new();
    t.seal(1_000);
    // Before the move: sealed, not applied, and it goes from the overlay.
    t.ask(set("k", &[], Value::Int(1)).ttl(500));
    assert_eq!(t.ends(0, "k"), Some((0, 1_500)), "in the overlay");
    t.seal(1_100);
    let data = t.seal(1_600).expect("k's expiry");
    assert_eq!(records(&data).iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [key("k")]);
    t.apply_all();
    assert_eq!((t.value(0, "k"), t.value(1, "k")), (None, None));
    // After the move: applied, then it goes from its place.
    t.ask(set("m", &[], Value::Int(1)).ttl(500));
    t.through(1_700);
    assert_eq!((t.ends(0, "m"), t.ends(1, "m")), (Some((2_100, 2_100)), Some((2_100, 2_100))));
    assert!(t.seal(2_100).is_none());
    let recs = t.through(2_101);
    assert_eq!(recs.iter().map(|r| r.key.clone()).collect::<Vec<_>>(), [key("m")]);
    assert_eq!((t.value(0, "m"), t.value(1, "m")), (None, None));
}

/// L12: after 10,000 moves of one row's end, the heap holds at most twice
/// the live ends plus 64 pairs.
#[test]
fn l12_the_heap_holds_its_bound() {
    let mut t = T::new();
    t.seal(1_000);
    t.ask(set("other", &[], Value::Int(1)).ttl(1_000_000));
    for i in 1..=10_000u64 {
        t.ask(set("x", &[], Value::Int(1)).ttl(1_000 + i));
        let (_, pairs, _, live) = t.on[0].g.expiry();
        assert_eq!(live, 2);
        assert!(pairs <= 2 * live + 64, "{pairs} pairs at move {i}");
        if i % 1_000 == 0 {
            t.through(1_000);
        }
    }
}

/// L13's plain model of the log end: each row there, with its end.
#[derive(Default)]
struct Model {
    rows: BTreeMap<String, u64>,
    now: Option<u64>,
}

/// L13's fold of the committed log: each row's value and end.
fn fold(log: &mut BTreeMap<Vec<u8>, (Vec<u8>, u64)>, recs: &[Rec]) {
    for r in recs {
        match (&r.value, r.path.is_empty()) {
            (Some(value), true) => {
                log.insert(r.key.clone(), (value.clone(), r.end.unwrap_or(0)));
            }
            (Some(value), false) => {
                let Some(row) = log.get_mut(&r.key) else { continue };
                let mut steps = Vec::new();
                let path: Vec<Step<'_>> = r.path.iter().map(|s| Step::Text(s)).collect();
                put_steps(&mut steps, &path);
                let path = Reader::new(&steps).steps().unwrap();
                let mut out = Vec::new();
                if let Ok(Edit::Changed) = set_at(&row.0, path, value, &mut out) {
                    row.0 = out;
                }
            }
            (None, true) => {
                log.remove(&r.key);
            }
            (None, false) => panic!("L13 makes no field remove"),
        }
    }
}

/// L13: seeded, 200 runs: sets with and without a ttl, field writes,
/// removes, touches, `expired` guards, seals at rising times, applies at
/// random lags, and now and then a loss and a gain, the new leader's tail
/// holding batches not yet applied; every answer, every expiry, and every
/// row and end on the leader and the follower read as a plain model reads
/// them.
#[test]
fn l13_seeded_runs_read_as_a_plain_model() {
    for seed in 1..=200u64 {
        run(seed);
    }
}

fn run(seed: u64) {
    let mut r = Seeded(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
    let mut t = T::new();
    let mut m = Model::default();
    let mut log: BTreeMap<Vec<u8>, (Vec<u8>, u64)> = BTreeMap::new();
    let mut clock = 1_000u64;
    let names = ["r0", "r1", "r2", "r3", "r4", "r5"];
    for step in 0..120i32 {
        let row = names[usize::try_from(r.below(6)).unwrap()];
        let ttl = [0, 0, 10, 20, 30, 50][usize::try_from(r.below(6)).unwrap()];
        let there = m.rows.contains_key(row);
        let end = m.rows.get(row).copied().unwrap_or(0);
        let ctx = format!("seed {seed} step {step} {row}");
        match r.below(10) {
            0..=2 => {
                let n = t.ask(set(row, &[], obj(&[("a", Value::Int(step))])).ttl(ttl));
                if ttl != 0 && m.now.is_none() {
                    assert_eq!(t.code(n), RETRY, "{ctx}");
                } else {
                    assert_eq!(t.code(n), 0, "{ctx}");
                    m.rows.insert(row.to_string(), if ttl == 0 { 0 } else { m.now.unwrap() + ttl });
                }
            }
            3 => {
                let n = t.ask(set(row, &["b"], Value::Int(step)));
                assert_eq!(t.code(n), if there { 0 } else { ABSENT_ROW }, "{ctx}");
            }
            4 => {
                let n = t.ask(remove(row, &[]));
                assert_eq!(t.code(n), 0, "{ctx}");
                m.rows.remove(row);
            }
            5 => {
                let ttl = ttl.max(10);
                let n = t.ask(touch(row, ttl));
                let want = match (m.now, there) {
                    (None, _) => RETRY,
                    (Some(_), false) => ABSENT_ROW,
                    (Some(now), true) => {
                        m.rows.insert(row.to_string(), now + ttl);
                        0
                    }
                };
                assert_eq!(t.code(n), want, "{ctx}");
            }
            6 => {
                let n = t.ask(set(row, &[], obj(&[("e", Value::Int(1))])).guard(G::Expired));
                let want = match (there, end, m.now) {
                    (false, _, _) => 0,
                    (true, 0, _) => CONFLICT,
                    (true, _, None) => RETRY,
                    (true, e, Some(now)) if e < now => 0,
                    _ => CONFLICT,
                };
                assert_eq!(t.code(n), want, "{ctx}");
                if want == 0 {
                    m.rows.insert(row.to_string(), 0);
                }
            }
            7 | 8 => {
                clock += r.below(30);
                let data = t.seal(clock);
                m.now = Some(clock);
                let mut want: BTreeSet<Vec<u8>> = BTreeSet::new();
                m.rows.retain(|k, e| {
                    let goes = *e != 0 && *e < clock;
                    if goes {
                        want.insert(key(k));
                    }
                    !goes
                });
                let recs = data.as_deref().map(records).unwrap_or_default();
                let gone: BTreeSet<Vec<u8>> =
                    recs.iter().filter(|x| x.reason.is_some()).map(|x| x.key.clone()).collect();
                assert_eq!(gone, want, "{ctx}: the expiries at {clock}");
                for x in recs.iter().filter(|x| x.reason.is_some()) {
                    assert_eq!((x.stream, x.number, x.floor), (0, x.seq, x.seq), "{ctx}");
                }
                let lag = usize::try_from(r.below(3)).unwrap();
                while t.leader().unapplied().len() > lag {
                    fold(&mut log, &records(&t.leader().unapplied()[0].2));
                    t.apply(1);
                }
                check(&t, &m, &log, &ctx);
            }
            _ => {
                if r.below(4) == 0 {
                    // A loss and a gain, with up to two batches sealed and
                    // not yet applied, which the new leader folds as its
                    // tail.
                    clock += 1;
                    t.seal(clock);
                    m.rows.retain(|_, e| *e == 0 || *e >= clock);
                    let lag = usize::try_from(r.below(3)).unwrap();
                    while t.leader().unapplied().len() > lag {
                        fold(&mut log, &records(&t.leader().unapplied()[0].2));
                        t.apply(1);
                    }
                    t.switch();
                    m.now = None;
                    check(&t, &m, &log, &ctx);
                }
            }
        }
    }
}

/// L13's check: both copies' applied rows and ends are the log's fold, and
/// the leader's ends at the log end are the model's.
fn check(t: &T, m: &Model, log: &BTreeMap<Vec<u8>, (Vec<u8>, u64)>, ctx: &str) {
    let rows: BTreeMap<Vec<u8>, Vec<u8>> = log.iter().map(|(k, v)| (k.clone(), v.0.clone())).collect();
    let ends: BTreeMap<Vec<u8>, u64> = log.iter().filter(|(_, v)| v.1 != 0).map(|(k, v)| (k.clone(), v.1)).collect();
    for i in 0..2 {
        assert_eq!(t.rows(i), rows, "{ctx}: copy {i}'s rows");
        assert_eq!(t.applied_ends(i), ends, "{ctx}: copy {i}'s applied ends");
    }
    for (row, &end) in &m.rows {
        assert_eq!(t.end_at_end(row), end, "{ctx}: {row}'s end at the log end");
    }
}

/// L14: a group whose rows have no end holds no table byte.
#[test]
fn l14_rows_with_no_end_hold_no_table_byte() {
    let mut t = T::new();
    t.seal(1_000);
    for round in 0..5u64 {
        let asks: Vec<Ask> = (0..100u64).map(|i| set(&format!("r{i}"), &[], Value::Int(1))).collect();
        t.asks(&asks);
        t.ask(set("r1", &["b"], Value::Int(2)));
        t.ask(remove("r2", &[]));
        t.through(1_000 + round);
    }
    for i in 0..2 {
        let (_, pairs, entries, live) = t.on[i].g.expiry();
        assert_eq!((pairs, entries, live), (0, 0, 0), "copy {i}");
    }
}

#[cfg(feature = "switch")]
#[test]
fn writer_time_4_switched_off_bites() {
    bites("writer-time.4", "l2_a_row_goes_at_the_first_seal_past_its_end");
}

#[cfg(feature = "switch")]
#[test]
fn writer_time_5_switched_off_bites() {
    bites("writer-time.5", "l2_a_row_goes_at_the_first_seal_past_its_end");
}

#[cfg(feature = "switch")]
#[test]
fn judged_writes_5_switched_off_bites() {
    bites("judged-writes.5", "l8_touch");
}

#[cfg(feature = "switch")]
#[test]
fn field_records_2_switched_off_bites() {
    bites("field-records.2", "l10_a_ttl_on_a_field_is_refused");
}

#[cfg(feature = "switch")]
#[test]
fn judged_writes_1_switched_off_bites_the_expired_guard() {
    bites("judged-writes.1", "l9_the_expired_guard");
}

#[cfg(feature = "switch")]
#[test]
fn writer_judging_8_switched_off_bites() {
    bites("writer-judging.8", "l8_touch");
}
