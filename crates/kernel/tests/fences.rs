//! Locks and fences (spec/SURFACE.md 5.16; DESIGN 2.5, "Fences"), through
//! the door, on a leader and a follower that applies the leader's batches
//! from their bytes:
//!
//! - F1: a seeded run against a plain model of the fence table, over two
//!   slots and a few names, tokens that rise and go back, plain and marked
//!   writers and resends, every write that raises (a set or remove of a
//!   row or a field, an op, a merge, a touch, a batch's item, a hand-in's
//!   change, a remove of nothing), batches and whole hand-ins put back,
//!   seals, applies, drops, losses and gains. After each step it checks
//!   every answer, both layers of the leader's table and the applied layer
//!   of the follower's, each table whole, so no fence is left over, and at
//!   each seal every record's lock;
//! - F2: each case by name;
//! - `fence_counts`, ignored: the counts spec/SURFACE.md 5.16 records;
//! - and each of the step's markers, switched off in a copy of this binary,
//!   turns its tests red.
//!
//! Every plain ask is in stream 1, numbered from 1 by the bench, with the
//! number before it 0, so no gap is ever met.

extern crate alloc;

use alloc::collections::BTreeMap;

use kernel::judge::{ABSENT_ROW, BAD_KEY, BAD_SHAPE, FIELD_TTL, LEFT_OUT, TOO_LARGE};
use kernel::{Answer, CallAsk, Input, Reply};
#[cfg(feature = "switch")]
use rule::copy::{bites, bites_each};
use wire::change::{Step, Steps, Type};
use wire::code::{DONE, FENCED, RETRY};
use wire::hand::Outcome as Ended;
use wire::record::{Body, HEAD_MOST};
use wire::slot::slot_of;
use wire::value::Value;
use wire::{Keys, Reader, Version};

mod common;
use common::ask::{self, add, batch, link, obj, op, other_part, remove, set, text, touch, v, Ask, O, P};
use common::bench::{hand_in, head, Bench};
use common::draw::Seeded;

/// A sealed batch's cap (`links.4`).
const CAP: u64 = 1 << 20;
/// What an empty batch takes in.
const ROOM_MOST: u64 = CAP - wire::batch::EMPTY as u64;
/// A record's most past its body (`batch.rs`).
const RECORD_MOST: u64 = HEAD_MOST + 3;
/// A ttl no seal of these tests passes, so no row expires.
const LONG: u64 = 1 << 40;

/// A lock as a record or a model names it: its name and its token.
type Lock = (String, Version);

/// The slot of partition `part`, in a group of two slots.
fn slot(part: &str) -> u16 {
    slot_of(part.as_bytes(), 1)
}

/// The version `(epoch, seq)`.
fn ver(epoch: u32, seq: u64) -> Version {
    Version::new(epoch, seq).unwrap()
}

/// A lock `name` at `token`.
fn lock(name: &str, token: Version) -> Option<Lock> {
    Some((name.to_string(), token))
}

/// The text of a list of steps, joined by `sep`.
fn steps(s: Steps<'_>, sep: &str) -> String {
    let parts: Vec<String> = s
        .map(|st| match st {
            Step::Text(t) => t.to_string(),
            Step::Number(n) => n.to_string(),
        })
        .collect();
    parts.join(sep)
}

/// One record of a sealed batch, as a test reads it: what it does, its
/// row's end if it carries one, and its lock.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Rec {
    what: String,
    end: Option<u64>,
    lock: Option<Lock>,
}

/// A record that does `what` with the lock `lock` and no end.
fn rec(what: &str, lock: Option<Lock>) -> Rec {
    Rec { what: what.to_string(), end: None, lock }
}

/// A sealed batch's records, read strictly.
fn records(data: &[u8]) -> Vec<Rec> {
    let mut keys = Keys::new();
    let batch = wire::batch::read(data, &mut keys).expect("a sealed batch reads strictly");
    let mut out = Vec::new();
    for r in batch.records() {
        let what = match r.body {
            Body::Change { change, .. } => {
                let verb = if change.ty() == Type::Remove { "remove" } else { "set" };
                let path = steps(change.path(), ".");
                let dot = if path.is_empty() { "" } else { "." };
                format!("{verb} {}{dot}{path}", steps(change.rows(), "/"))
            }
            Body::Outcome { row, outcome, .. } => format!("{outcome:?} {}", steps(row, "/")),
            Body::Mark { .. } => "mark".to_string(),
            _ => "other".to_string(),
        };
        let lock = r.lock().map(|l| (l.name.to_string(), l.token));
        out.push(Rec { what, end: r.ending().map(|e| e.end), lock });
    }
    out
}

/// A table as a test reads it: each lock by its slot and name, its fence
/// applied and at the log end. A fence made by a raise put back or dropped
/// is taken out with it, so every fence the table holds is one a record
/// in the log, or in the open batch, raised.
type Table = BTreeMap<(u16, String), (Version, Version)>;

/// Copy `j`'s fence table, which holds one fence a lock in a slot.
fn table(j: &Bench) -> Table {
    let mut out = Table::new();
    let mut made = 0;
    j.g.fences(&mut |slot, name, applied, end| {
        made += 1;
        assert!(out.insert((slot, name.to_string()), (applied, end)).is_none(), "two fences for {slot} {name}");
    });
    assert_eq!(out.len(), made);
    out
}

/// The same, its applied layer alone, as a follower's is read: every
/// fence it holds, each raised by a record it applied.
fn applied(j: &Bench) -> BTreeMap<(u16, String), Version> {
    table(j).into_iter().map(|(k, (a, _))| (k, a)).collect()
}

/// A table of the entries `(part, name, applied, end)`.
fn of(entries: &[(&str, &str, Version, Version)]) -> Table {
    entries.iter().map(|&(p, n, a, e)| ((slot(p), n.to_string()), (a, e))).collect()
}

/// The answer to ask `n` of copy `copy` that `j` gave in its last step or
/// that waits, the latest: its code and the version its `current` names.
fn said(j: &Bench, n: u64, copy: u64) -> (u8, Option<Version>) {
    said_on(j, link(copy), n)
}

/// The same, of the ask `n` whose token names `link`: one given in the
/// last step first, else the latest that waits.
fn said_on(j: &Bench, link: u32, n: u64) -> (u8, Option<Version>) {
    let named = |a: &Answer| a.reply.ask == n && a.reply.link == link;
    let mut waiting: Vec<Answer> = Vec::new();
    j.g.waiting(&mut |a| waiting.push(a));
    let a = j.fx.answers.iter().rfind(|a| named(a)).or_else(|| waiting.iter().rfind(|a| named(a)));
    let a = a.unwrap_or_else(|| panic!("no answer to ask {n} on link {link}"));
    (a.code, a.current)
}

/// The link a deriver's marked asks come in on, so their numbers are told
/// from the plain writer's.
const MARKED: u32 = 20;

/// `a` as a deriver's marked write numbered `number`, on [`MARKED`].
fn derived(a: Ask, number: u64) -> Ask {
    Ask { token: Some((MARKED, number)), ..a.derived(number) }
}

/// A leader and a follower, the follower applying the leader's batches
/// from their bytes; their roles swap at a switch.
struct T {
    on: [Bench; 2],
    /// Which copy leads.
    lead: usize,
    /// The clock the next seal reads.
    clock: u64,
}

impl T {
    fn new() -> T {
        T { on: [Bench::lead(1), Bench::follower()], lead: 0, clock: 1_000 }
    }

    fn leader(&mut self) -> &mut Bench {
        &mut self.on[self.lead]
    }

    fn ask(&mut self, a: Ask) -> u64 {
        self.leader().ask(a)
    }

    /// The answer to ask `n`, a first send's.
    fn said(&self, n: u64) -> (u8, Option<Version>) {
        said(&self.on[self.lead], n, 0)
    }

    /// The leader's table.
    fn table(&self) -> Table {
        table(&self.on[self.lead])
    }

    /// A seal, the batch given its place at once: its records, if it held
    /// any.
    fn seal(&mut self) -> Option<Vec<Rec>> {
        self.clock += 1;
        let clock = self.clock;
        let l = self.leader();
        let data = l.at(clock).seal();
        if data.is_empty() {
            return None;
        }
        l.place();
        let entry = l.log.last()?.clone();
        self.on[1 - self.lead].log.push(entry);
        Some(records(&data))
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

    /// A seal and every batch applied: the batch's records.
    fn through(&mut self) -> Vec<Rec> {
        let recs = self.seal().unwrap_or_default();
        self.apply(usize::MAX);
        recs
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

    /// The open batch sealed and dropped by Raft before its place.
    fn drop(&mut self) {
        self.clock += 1;
        let clock = self.clock;
        let l = self.leader();
        if l.at(clock).seal().is_empty() {
            return;
        }
        l.drop_batch(None);
    }

    /// A call on `["p", "h"]` taken, `number` its name and the first of its
    /// writer's (stream 100 + `number`): its take record goes into the open
    /// batch.
    fn call(&mut self, number: u64) {
        let rows = ask::key(P, "h");
        let steps = Reader::new(&rows).steps().unwrap();
        let reply = Reply { link: 9, tag: 4, ask: 1_000 + number, session: 9 };
        let call = CallAsk { reply, stream: 100 + number, number: 1, floor: 0, copy: 0, before: 0, rows: steps };
        self.leader().step(Input::Call(call));
    }

    /// A hand-in for the call `number` of `writes`, numbered 1 up in its
    /// run, taken `whole` or not: each answer its writes are given, at
    /// once or waiting, in the order judged.
    fn handed(&mut self, number: u64, whole: bool, writes: &[Ask]) -> Vec<(u8, Option<Version>)> {
        let bytes = hand_in(&head((9, 1_000 + number)), Ended::Goes, whole, writes);
        self.leader().step(Input::HandIn(&bytes));
        let l = &self.on[self.lead];
        let mut all: Vec<Answer> = l.fx.answers.clone();
        l.g.waiting(&mut |a| all.push(a));
        all.iter().filter(|a| (a.reply.link, a.reply.ask) == (9, 1_000 + number)).map(|a| (a.code, a.current)).collect()
    }
}

/// F2: a write taken under a lock raises the fence at the log end as it
/// is judged (`fence-tokens.2`); its record carries the lock, field 13;
/// and each copy's apply raises its applied layer from it, the leader's
/// from its tail rows and the follower's from the bytes.
#[test]
fn f2_a_write_under_a_lock_is_taken_and_raises_the_fence() {
    let mut t = T::new();
    let n = t.ask(set("x", &[], Value::Int(1)).under("job", v(5)));
    assert_eq!(t.said(n), (DONE, None));
    assert_eq!(t.table(), of(&[(P, "job", Version::ZERO, v(5))]), "raised at the log end as it is judged");
    assert_eq!(t.seal(), Some(vec![rec("set p/x", lock("job", v(5)))]));
    assert_eq!(t.table(), of(&[(P, "job", Version::ZERO, v(5))]), "not applied yet");
    t.apply(1);
    assert_eq!(t.table(), of(&[(P, "job", v(5), v(5))]));
    assert_eq!(applied(&t.on[1]), BTreeMap::from([((slot(P), "job".to_string()), v(5))]), "the follower's");
    // A write with no lock raises nothing and carries none.
    t.ask(set("y", &[], Value::Int(1)));
    assert_eq!(t.through(), [rec("set p/y", None)]);
    assert_eq!(t.table(), of(&[(P, "job", v(5), v(5))]));
}

/// F2, picks 1 and 2: a token below the fence at the log end is `fenced`,
/// its answer naming the fence, and leaves no record; one equal to it
/// passes, since a holder writes many times under one; one above raises
/// it. Epochs order first.
#[test]
fn f2_a_token_below_the_fence_is_fenced_and_one_equal_passes() {
    let mut j = Bench::lead(1);
    j.ask(set("x", &[], Value::Int(1)).under("job", v(5)));
    let n = j.ask(set("x", &[], Value::Int(2)).under("job", v(4)));
    assert_eq!(said(&j, n, 0), (FENCED, Some(v(5))));
    assert_eq!(j.count(), 1, "a first send's refusal leaves no record");
    let n = j.ask(set("x", &[], Value::Int(3)).under("job", v(5)));
    assert_eq!(said(&j, n, 0).0, DONE, "equal passes");
    let n = j.ask(set("x", &[], Value::Int(4)).under("job", ver(1, 1)));
    assert_eq!(said(&j, n, 0).0, DONE, "a later epoch is above");
    let n = j.ask(set("x", &[], Value::Int(5)).under("job", v(900)));
    assert_eq!(said(&j, n, 0), (FENCED, Some(ver(1, 1))), "an earlier epoch is below");
    assert_eq!(table(&j), of(&[(P, "job", Version::ZERO, ver(1, 1))]));
    assert_eq!(j.count(), 3);
}

/// F2: a fence is one lock's in one slot: the same name in another slot,
/// and another name in the same slot, are other fences.
#[test]
fn f2_a_fence_is_one_locks_in_one_slot() {
    let q = other_part();
    let mut j = Bench::lead(1);
    j.ask(set("x", &[], Value::Int(1)).under("job", v(5)));
    let n = j.ask(set("x", &[], Value::Int(1)).part(q).under("job", v(2)));
    assert_eq!(said(&j, n, 0).0, DONE, "another slot");
    let n = j.ask(set("y", &[], Value::Int(1)).under("other", v(1)));
    assert_eq!(said(&j, n, 0).0, DONE, "another name");
    let n = j.ask(set("x", &[], Value::Int(1)).part(q).under("job", v(1)));
    assert_eq!(said(&j, n, 0), (FENCED, Some(v(2))));
    let want =
        of(&[(P, "job", Version::ZERO, v(5)), (q, "job", Version::ZERO, v(2)), (P, "other", Version::ZERO, v(1))]);
    assert_eq!(table(&j), want);
}

/// F2: a fence stays after the lock's row is gone (`fence-tokens.2`): the
/// lock row removed with no lock, applied, the next write under an older
/// token on any row is still `fenced`.
#[test]
fn f2_a_fence_stays_after_its_row_is_gone() {
    let mut t = T::new();
    t.ask(set("job", &[], obj(&[("holder", text("a"))])).under("job", v(5)));
    t.ask(remove("job", &[]));
    t.through();
    assert_eq!(t.on[0].value("job"), None);
    let n = t.ask(set("x", &[], Value::Int(1)).under("job", v(3)));
    assert_eq!(t.said(n), (FENCED, Some(v(5))));
    assert_eq!(t.table(), of(&[(P, "job", v(5), v(5))]));
}

/// F2: the test sits where step 6's row puts it (DESIGN 2.5): after what
/// is left out, `bad-key`, `field-ttl`, a ttl's `retry` before the term's
/// first seal, the inherited names and `too-large`; before `shape-rule.3`,
/// `shape-rule.2` and `absent-row`. A refusal raises nothing.
#[test]
fn f2_the_test_sits_where_step_6_puts_it() {
    let mut j = Bench::lead(1);
    j.ask(set("x", &[], obj(&[("a", text("t"))])));
    j.ask(set("y", &[], Value::Int(1)).under("job", v(5)));
    let low = |a: Ask| a.under("job", v(1));
    let cases = [
        ("a count that does not match", low(set("x", &[], Value::Int(1))).count(2), LEFT_OUT),
        ("an insert", low(ask::ask("x", &[], ask::What::Insert(Value::Int(1)))), LEFT_OUT),
        ("__proto__", low(set("x", &["__proto__"], Value::Int(1))), BAD_KEY),
        ("a ttl on a field", low(set("x", &["a"], Value::Int(1))).ttl(100), FIELD_TTL),
        ("a ttl before the first seal", low(set("x", &[], Value::Int(1))).ttl(100), RETRY),
        ("an inherited name", low(set("x", &["toString"], Value::Int(1))), LEFT_OUT),
    ];
    for (what, a, code) in cases {
        let n = j.ask(a);
        assert_eq!(said(&j, n, 0).0, code, "{what}");
    }
    // A write past what a batch holds is `never` once the open batch is
    // empty; the fence stays at the log end.
    j.append();
    let cases = [
        ("more than a batch holds", low(set("x", &[], Value::Bytes(vec![0; 1 << 20]))), TOO_LARGE),
        ("a step below a text", low(set("x", &["a", "b"], Value::Int(1))), FENCED),
        ("a field of a row not there", low(set("none", &["a"], Value::Int(1))), FENCED),
    ];
    for (what, a, code) in cases {
        let n = j.ask(a);
        assert_eq!(said(&j, n, 0).0, code, "{what}");
    }
    // Past the fence, the shape rules: and a refusal raises nothing.
    let n = j.ask(set("x", &["a", "b"], Value::Int(1)).under("job", v(6)));
    assert_eq!(said(&j, n, 0), (BAD_SHAPE, None));
    let n = j.ask(set("none", &["a"], Value::Int(1)).under("job", v(7)));
    assert_eq!(said(&j, n, 0), (ABSENT_ROW, None));
    assert_eq!(table(&j), of(&[(P, "job", Version::ZERO, v(5))]));
    assert_eq!(j.count(), 0, "no refusal left a record");
}

/// F2: a refusal raises nothing and its record carries no lock: a resend
/// refused `absent-row` under a token above the fence is logged as an
/// outcome with no more flags.
#[test]
fn f2_a_logged_refusal_carries_no_lock() {
    let mut t = T::new();
    t.ask(set("y", &[], Value::Int(1)).under("job", v(5)));
    let a = set("none", &["a"], Value::Int(1)).under("job", v(9));
    let n = t.ask(a.clone());
    assert_eq!(t.said(n), (ABSENT_ROW, None));
    t.ask(a.again(n, 1));
    assert_eq!(said(&t.on[0], n, 1), (ABSENT_ROW, None));
    let recs = t.through();
    assert_eq!(recs, [rec("set p/y", lock("job", v(5))), rec(&format!("Refusal({ABSENT_ROW}) p/none"), None)]);
    assert_eq!(t.table(), of(&[(P, "job", v(5), v(5))]));
}

/// F2, pick 2: every write taken raises, and its first record carries the
/// lock: a set and a remove of a row and of a field, an op, a merge on an
/// object (its first field set alone) and on a row not there, a touch
/// (field 12, then 13), a remove of nothing, each item of a batch, and a
/// hand-in's change. The follower applies each from the bytes to the same
/// rows and the same table.
#[test]
fn f2_every_write_taken_raises_and_its_first_record_carries_the_lock() {
    let mut t = T::new();
    t.seal();
    let k = |seq| lock("k", v(seq));
    let asks = [
        set("a", &[], Value::Int(1)).under("k", v(1)),
        remove("a", &[]).under("k", v(2)),
        set("b", &[], obj(&[("n", Value::Int(1))])),
        set("b", &["c"], Value::Int(1)).under("k", v(3)),
        remove("b", &["c"]).under("k", v(4)),
        add("b", &["n"], Value::Int(2)).under("k", v(5)),
        op("b", &[], O::Merge, obj(&[("x", Value::Int(1)), ("y", Value::Int(2))])).under("k", v(6)),
        op("m", &[], O::Merge, obj(&[("x", Value::Int(1))])).under("k", v(7)),
        touch("b", LONG).under("k", v(8)),
        remove("none", &[]).under("k", v(9)),
        batch(&[set("c", &[], Value::Int(1)).under("k", v(10)), set("d", &[], Value::Int(1)).under("j", v(1))]),
    ];
    for a in asks {
        let n = t.ask(a.clone());
        assert_eq!(t.said(n).0, DONE, "{a:?}");
    }
    t.call(1);
    assert_eq!(t.handed(1, false, &[set("e", &[], Value::Int(1)).under("k", v(11))]), [(DONE, None)]);
    let recs = t.seal().unwrap();
    let want = [
        rec("set p/a", k(1)),
        rec("remove p/a", k(2)),
        rec("set p/b", None),
        rec("set p/b.c", k(3)),
        rec("remove p/b.c", k(4)),
        rec("set p/b.n", k(5)),
        rec("set p/b.x", k(6)),
        rec("set p/b.y", None),
        rec("set p/m", k(7)),
        Rec { end: Some(t.clock - 1 + LONG), ..rec("set p/b", k(8)) },
        rec("Nothing p/none", k(9)),
        rec("set p/c", k(10)),
        rec("set p/d", lock("j", v(1))),
        rec("CallTaken p/h", None),
        rec("set p/e", k(11)),
    ];
    assert_eq!(recs, want);
    assert_eq!(t.table(), of(&[(P, "j", Version::ZERO, v(1)), (P, "k", Version::ZERO, v(11))]));
    t.apply(1);
    assert_eq!(t.table(), of(&[(P, "j", v(1), v(1)), (P, "k", v(11), v(11))]));
    assert_eq!(applied(&t.on[1]), applied(&t.on[0]), "the follower's, from the bytes");
    assert_eq!(t.on[1].rows(), t.on[0].rows(), "the same rows, a merge's run among them");
}

/// F2, pick 2: a remove of nothing under a lock (a deriver's bump may
/// change nothing, API.md 3.11): its outcome carries the lock and raises,
/// answered done with the row's version, (0, 0) for a row never written;
/// each copy's apply raises from it.
#[test]
fn f2_a_remove_of_nothing_carries_the_lock_and_raises() {
    let mut t = T::new();
    let n = t.ask(remove("none", &[]).under("bump", v(3)));
    assert_eq!(said(&t.on[0], n, 0), (DONE, None));
    assert_eq!(t.on[0].answer(n).version, Some(0));
    let n = t.ask(remove("none", &["f"]).under("bump", v(4)));
    assert_eq!(said(&t.on[0], n, 0), (DONE, None));
    let recs = t.through();
    assert_eq!(recs, [rec("Nothing p/none", lock("bump", v(3))), rec("Nothing p/none", lock("bump", v(4)))]);
    assert_eq!(t.table(), of(&[(P, "bump", v(4), v(4))]));
    assert_eq!(applied(&t.on[1]), applied(&t.on[0]));
}

/// F2, pick 3: a deriver's marked write refused `fenced` is logged on no
/// copy, a resend's included, so its mark does not rise and the right
/// writer's copy of the same number lands (V5-20 item 16). A plain
/// resend refused `fenced` is logged as other refusals are, with no lock,
/// and answered at its commit with the fence; a repeat of it is answered
/// from its kept answer, which names no fence, since no copy reads a fence
/// from a refusal's record (SHAPES 5.2).
#[test]
fn f2_a_marked_write_refused_fenced_is_never_logged() {
    let mut t = T::new();
    t.ask(set("y", &[], Value::Int(1)).under("job", v(5)));
    t.through();
    let marked = derived(set("x", &[], Value::Int(1)).under("job", v(4)), 1);
    t.ask(marked.clone());
    assert_eq!(said_on(&t.on[0], MARKED, 1), (FENCED, Some(v(5))));
    t.ask(Ask { token: Some((MARKED + 1, 1)), ..marked.copy(1) });
    assert_eq!(said_on(&t.on[0], MARKED + 1, 1), (FENCED, Some(v(5))));
    assert_eq!(t.leader().count(), 0, "neither is logged");
    // The same number from the lock's holder: judged, not a repeat.
    t.ask(derived(set("x", &[], Value::Int(2)).under("job", v(5)), 1));
    assert_eq!(said_on(&t.on[0], MARKED, 1), (DONE, None));
    assert_eq!(t.through(), [rec("set p/x", lock("job", v(5)))]);
    // A plain write: a first send's refusal is not logged, a resend's is.
    let a = set("z", &[], Value::Int(1)).under("job", v(2));
    let n = t.ask(a.clone());
    assert_eq!(t.said(n), (FENCED, Some(v(5))));
    assert_eq!(t.leader().count(), 0);
    t.ask(a.clone().again(n, 1));
    assert_eq!(t.leader().count(), 1, "the resend is logged");
    assert_eq!(said(&t.on[0], n, 1), (FENCED, Some(v(5))), "waiting on its record");
    assert_eq!(t.seal(), Some(vec![rec(&format!("Refusal({FENCED}) p/z"), None)]));
    let index = t.leader().log.last().unwrap().0;
    let sent = t.leader().commit(index);
    assert_eq!(sent.iter().map(|s| (s.ask, s.code, s.current)).collect::<Vec<_>>(), [(n, FENCED, Some(5))]);
    for j in &mut t.on {
        j.apply(index);
    }
    // A repeat: its kept answer, `fenced` with no fence named.
    t.ask(a.again(n, 2));
    assert_eq!(said(&t.on[0], n, 2), (FENCED, None));
}

/// F2, pick 2: a batch is refused `fenced` whole, and its raises are put
/// back with its records; each item sees the raises of the items before
/// it. The answer names the fence as it stands once the batch is put back,
/// as a `conflict` names the row's version then.
#[test]
fn f2_a_batch_is_fenced_whole_and_its_raises_put_back() {
    let mut j = Bench::lead(1);
    j.ask(set("y", &[], Value::Int(1)).under("L", v(5)));
    let n =
        j.ask(batch(&[set("a", &[], Value::Int(1)).under("L", v(10)), set("b", &[], Value::Int(1)).under("L", v(7))]));
    assert_eq!(said(&j, n, 0), (FENCED, Some(v(5))), "fenced by the first item's raise, named as put back");
    assert_eq!((j.count(), table(&j)), (1, of(&[(P, "L", Version::ZERO, v(5))])));
    let n =
        j.ask(batch(&[set("b", &[], Value::Int(1)).under("L", v(7)), set("a", &[], Value::Int(1)).under("L", v(10))]));
    assert_eq!(said(&j, n, 0).0, DONE);
    assert_eq!((j.count(), table(&j)), (3, of(&[(P, "L", Version::ZERO, v(10))])));
    // Put back by another item's refusal: the raises go too.
    let a =
        batch(&[set("c", &[], Value::Int(1)).under("L", v(11)), set("none", &["f"], Value::Int(1)).under("M", v(1))]);
    let n = j.ask(a);
    assert_eq!(said(&j, n, 0), (ABSENT_ROW, None));
    assert_eq!((j.count(), table(&j)), (3, of(&[(P, "L", Version::ZERO, v(10))])));
}

/// F2, pick 2: a whole hand-in is refused `fenced` whole and its raises put
/// back; one not whole is judged change by change.
#[test]
fn f2_a_whole_hand_in_is_fenced_whole() {
    let mut t = T::new();
    t.ask(set("y", &[], Value::Int(1)).under("L", v(5)));
    t.call(1);
    let writes = [set("a", &[], Value::Int(1)).under("L", v(10)), set("b", &[], Value::Int(1)).under("L", v(7))];
    assert_eq!(t.handed(1, true, &writes), [(FENCED, Some(v(5)))]);
    assert_eq!((t.leader().count(), t.table()), (2, of(&[(P, "L", Version::ZERO, v(5))])));
    t.call(2);
    assert_eq!(t.handed(2, false, &writes), [(DONE, None), (FENCED, Some(v(10)))]);
    assert_eq!(t.table(), of(&[(P, "L", Version::ZERO, v(10))]));
    let recs = t.through();
    assert_eq!(
        recs.iter().filter_map(|r| r.lock.clone()).collect::<Vec<_>>(),
        [("L".into(), v(5)), ("L".into(), v(10))]
    );
    assert_eq!(applied(&t.on[1]), applied(&t.on[0]));
}

/// F2: a drop and a loss set each fence a dropped tail row raised back to
/// its applied layer; a gain folds the tail into the log end from the
/// applied layer; the applies raise the applied layer on both copies.
#[test]
fn f2_a_drop_and_a_loss_put_the_log_end_back_and_a_gain_folds_the_tail() {
    let mut t = T::new();
    t.ask(set("a", &[], Value::Int(1)).under("L", v(5)));
    t.seal();
    t.ask(set("b", &[], Value::Int(1)).under("L", v(9)));
    t.ask(set("b", &[], Value::Int(1)).under("M", v(1)));
    assert_eq!(t.table(), of(&[(P, "L", Version::ZERO, v(9)), (P, "M", Version::ZERO, v(1))]));
    t.drop();
    assert_eq!(t.table(), of(&[(P, "L", Version::ZERO, v(5))]), "the batch placed folds again");
    t.ask(set("b", &[], Value::Int(1)).under("L", v(9)));
    t.switch();
    assert_eq!(table(&t.on[0]), Table::new(), "the old leader's log end is its applied layer");
    assert_eq!(t.table(), of(&[(P, "L", Version::ZERO, v(5))]), "the new leader's, folded from its tail");
    let n = t.ask(set("b", &[], Value::Int(1)).under("L", v(4)));
    assert_eq!(t.said(n), (FENCED, Some(v(5))));
    t.apply(usize::MAX);
    assert_eq!(t.table(), of(&[(P, "L", v(5), v(5))]));
    assert_eq!(applied(&t.on[0]), applied(&t.on[1]));
    // The new leader's own batch applies from its tail rows.
    t.ask(set("c", &[], Value::Int(1)).under("L", v(6)));
    t.through();
    assert_eq!(t.table(), of(&[(P, "L", v(6), v(6))]));
    assert_eq!(applied(&t.on[0]), applied(&t.on[1]));
}

/// F2: a fence a raise made goes with the raise when it is put back or
/// dropped, so refusals and drops leave the table no larger: 1,000 batches
/// each refused by its second item, the first under a lock never raised; a
/// batch of a new lock dropped; and a loss, whose leader takes out the
/// fences its unapplied raises made, which the next leader makes again from
/// its tail. Leader and follower end with the same fences.
#[test]
fn f2_a_fence_made_by_a_raise_put_back_or_dropped_goes_with_it() {
    let mut t = T::new();
    t.ask(set("y", &[], Value::Int(1)).under("kept", v(1)));
    t.through();
    let one = of(&[(P, "kept", v(1), v(1))]);
    for i in 0..1_000u64 {
        let a =
            batch(&[set("a", &[], Value::Int(1)).under(&format!("n{i}"), v(2)), set("none", &["f"], Value::Int(1))]);
        let n = t.ask(a);
        assert_eq!(t.said(n), (ABSENT_ROW, None));
    }
    assert_eq!(t.table(), one, "the put back took its fences out");
    assert_eq!(applied(&t.on[1]), applied(&t.on[0]));
    // The index made room for none of them: a new lock still finds its
    // place, and every fence reads back.
    t.ask(set("a", &[], Value::Int(1)).under("n7", v(3)));
    assert_eq!(t.table(), of(&[(P, "kept", v(1), v(1)), (P, "n7", Version::ZERO, v(3))]));
    t.drop();
    assert_eq!(t.table(), one, "the drop took the fence its batch made out");
    for i in 0..100u64 {
        t.ask(set("a", &[], Value::Int(1)).under(&format!("d{i}"), v(4)));
    }
    t.ask(set("a", &[], Value::Int(1)).under("kept", v(4)));
    t.seal();
    t.switch();
    assert_eq!(table(&t.on[1 - t.lead]), one, "the old leader's loss took its fences out");
    let mut folded = of(&[(P, "kept", v(1), v(4))]);
    folded.extend((0..100).map(|i| ((slot(P), format!("d{i}")), (Version::ZERO, v(4)))));
    assert_eq!(t.table(), folded, "the new leader's, made again from its tail");
    for i in 0..100u64 {
        t.ask(set("a", &[], Value::Int(1)).under(&format!("d{i}"), v(5)));
    }
    t.through();
    assert_eq!(t.table().len(), 101);
    assert_eq!(applied(&t.on[1 - t.lead]), applied(&t.on[t.lead]));
}

/// The most bytes a whole-row set of `x` to bytes can hold while its
/// record's most stays `under` bytes below an empty batch's room.
fn filling(under: u64) -> usize {
    let room = ROOM_MOST - under - RECORD_MOST - u64::try_from(ask::key(P, "x").len()).unwrap() - 1;
    let mut n = room - 1;
    while 1 + u64::from(wire::num::varint_len(n)) + n > room {
        n -= 1;
    }
    assert_eq!(1 + u64::from(wire::num::varint_len(n)) + n, room, "the most is exactly {under} below the room");
    usize::try_from(n).unwrap()
}

/// F2: a lock's bytes are reckoned at the cap: the more-flags byte and
/// field 13. A set whose record's most is 7 bytes below an empty batch's
/// room takes the lock `job` at (0, 5), and one 6 bytes below is
/// `too-large` under it, though it fits with none.
#[test]
fn f2_a_locks_bytes_are_reckoned_at_the_cap() {
    // The lock's bytes: the more-flags byte, the name's length and its 3
    // bytes, and the token's two varints.
    assert_eq!(1 + 1 + 3 + 1 + 1, 7);
    for (under, code) in [(6, TOO_LARGE), (7, DONE)] {
        let mut j = Bench::lead(1);
        let plain = j.ask(set("x", &[], Value::Bytes(vec![0; filling(under)])));
        assert_eq!(said(&j, plain, 0).0, DONE, "no lock: fits");
        let mut j = Bench::lead(1);
        let n = j.ask(set("x", &[], Value::Bytes(vec![0; filling(under)])).under("job", v(5)));
        assert_eq!(said(&j, n, 0).0, code, "{under} bytes below the room");
        let data = j.seal();
        assert!(u64::try_from(data.len()).unwrap() <= CAP);
    }
}

/// F2: a single write with a ttl and a lock is reckoned with both
/// (`Group::one`): the ttl's 19 bytes and the lock's 7. A set whose
/// record's most is 26 bytes below an empty batch's room is taken with
/// both, and one 25 below is `too-large`, though it fits with either
/// alone.
#[test]
fn f2_a_ttl_beside_a_lock_is_reckoned_at_the_cap() {
    let write = |under: u64, ttl: bool, lock: bool| {
        let a = set("x", &[], Value::Bytes(vec![0; filling(under)]));
        let a = if ttl { a.ttl(100) } else { a };
        let a = if lock { a.under("job", v(5)) } else { a };
        // A seal first gives the group its writer time, which a ttl needs.
        let mut j = Bench::lead(1);
        j.at(1_000).seal();
        let n = j.ask(a);
        let code = said(&j, n, 0).0;
        assert!(u64::try_from(j.at(1_100).seal().len()).unwrap() <= CAP);
        code
    };
    assert_eq!(write(25, true, false), DONE, "a ttl alone fits");
    assert_eq!(write(25, false, true), DONE, "a lock alone fits");
    assert_eq!(write(25, true, true), TOO_LARGE, "both: a byte past the room");
    assert_eq!(write(26, true, true), DONE, "both: at the room");
}

/// F2: a batch's item under a lock is reckoned with the lock's bytes: the
/// longest second item a batch takes after a plain first is 7 bytes
/// longer than the longest it takes after the same first under `job` at
/// (0, 5); a byte past that, the batch is `too-large`.
#[test]
fn f2_a_batch_items_lock_is_reckoned_at_the_cap() {
    let pair = |lock: bool, n: usize| {
        let first = set("x", &[], Value::Int(1));
        let first = if lock { first.under("job", v(5)) } else { first };
        let mut j = Bench::lead(1);
        let n = j.ask(batch(&[first, set("y", &[], Value::Bytes(vec![0; n]))]));
        let code = said(&j, n, 0).0;
        assert!(u64::try_from(j.seal().len()).unwrap() <= CAP);
        code
    };
    let (mut lo, mut hi) = (1 << 19, 1 << 20);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if pair(false, mid) == DONE {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    assert_eq!(pair(false, lo + 1), TOO_LARGE);
    assert_eq!(pair(true, lo - 7), DONE);
    assert_eq!(pair(true, lo - 6), TOO_LARGE);
}

/// F2: a touch under a lock is reckoned with the lock's bytes once its
/// row's value is read: the longest row a touch takes with no lock is 7
/// bytes longer than the longest it takes under `job` at (0, 5).
#[test]
fn f2_a_touchs_lock_is_reckoned_with_its_row() {
    let touched = |lock: bool, n: usize| {
        let mut j = Bench::lead(1);
        j.ask(set("x", &[], Value::Bytes(vec![0; n])));
        j.append();
        let a = touch("x", LONG);
        let n = j.ask(if lock { a.under("job", v(5)) } else { a });
        let code = said(&j, n, 0).0;
        assert!(u64::try_from(j.seal().len()).unwrap() <= CAP);
        code
    };
    let (mut lo, mut hi) = (1 << 19, 1 << 20);
    while hi - lo > 1 {
        let mid = (lo + hi) / 2;
        if touched(false, mid) == DONE {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    assert_eq!(touched(false, lo + 1), TOO_LARGE);
    assert_eq!(touched(true, lo - 7), DONE);
    assert_eq!(touched(true, lo - 6), TOO_LARGE);
}

/// F2: the table keeps every fence as it grows: 1,000 names in each slot,
/// each raised and each read back, the same on the follower.
#[test]
fn f2_the_table_keeps_every_fence_as_it_grows() {
    let mut t = T::new();
    let q = other_part();
    for i in 0..1_000u64 {
        t.ask(set("x", &[], Value::Int(1)).under(&format!("n{i}"), v(i + 1)));
        t.ask(set("x", &[], Value::Int(1)).part(q).under(&format!("n{i}"), v(i + 2)));
        if i % 100 == 99 {
            t.through();
        }
    }
    let table = t.table();
    assert_eq!(table.len(), 2_000);
    for i in 0..1_000u64 {
        assert_eq!(table[&(slot(P), format!("n{i}"))], (v(i + 1), v(i + 1)));
        assert_eq!(table[&(slot(q), format!("n{i}"))], (v(i + 2), v(i + 2)));
    }
    assert_eq!(applied(&t.on[1]), applied(&t.on[0]));
    // Each read back by the judge, below its fence and at it, and by each
    // copy's apply again: still one fence a lock in a slot.
    for i in 0..1_000u64 {
        let n = t.ask(set("x", &[], Value::Int(1)).under(&format!("n{i}"), v(i)));
        assert_eq!(t.said(n), (FENCED, Some(v(i + 1))), "n{i}");
        t.ask(set("x", &[], Value::Int(1)).part(q).under(&format!("n{i}"), v(i + 2)));
        if i % 100 == 99 {
            t.through();
        }
    }
    assert_eq!(t.table(), table);
    assert_eq!(applied(&t.on[1]), applied(&t.on[0]));
}

/// What a write does in F1's model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// A whole-row set of an object.
    Set,
    /// A whole-row remove.
    Remove,
    /// A field set, one text step deep.
    Field,
    /// A field remove.
    Unfield,
    /// An op on a field.
    Add,
    /// A merge of two keys.
    Merge,
    /// A touch.
    Touch,
}

/// One record the model expects, in the order judged: its lock, by slot,
/// and what it leaves its row: there, gone, or as it was.
#[derive(Clone, Debug)]
struct MRec {
    lock: Option<(u16, Lock)>,
    row: Option<(String, bool)>,
    /// A deriver's number it notes.
    mark: Option<u64>,
}

/// The model: the batches placed in the log, in order, with whether each
/// is applied, and the open batch's records; and whether W is set.
#[derive(Default)]
struct Model {
    placed: Vec<(Vec<MRec>, bool)>,
    open: Vec<MRec>,
    w: bool,
}

/// What a write gives in the model: its answer and its records.
type Judged = ((u8, Option<Version>), Vec<MRec>);

impl Model {
    /// Every record the log end holds, in order.
    fn end_recs(&self) -> impl Iterator<Item = &MRec> {
        self.placed.iter().flat_map(|(r, _)| r).chain(&self.open)
    }

    /// The table the model holds: each fence applied and at the log end.
    fn table(&self) -> Table {
        let mut out = Table::new();
        for (recs, applied) in &self.placed {
            for (s, (name, token)) in recs.iter().filter_map(|r| r.lock.clone()) {
                let e = out.entry((s, name)).or_insert((Version::ZERO, Version::ZERO));
                e.1 = e.1.max(token);
                if *applied {
                    e.0 = e.0.max(token);
                }
            }
        }
        for (s, (name, token)) in self.open.iter().filter_map(|r| r.lock.clone()) {
            let e = out.entry((s, name)).or_insert((Version::ZERO, Version::ZERO));
            e.1 = e.1.max(token);
        }
        out
    }

    /// Whether `row` is there at the log end, with `more` judged after it.
    fn here(&self, row: &str, more: &[MRec]) -> bool {
        let mut here = false;
        for r in self.end_recs().chain(more) {
            if let Some((k, there)) = &r.row {
                if k == row {
                    here = *there;
                }
            }
        }
        here
    }

    /// The fence of lock `name` in slot `s` at the log end, with `more`.
    fn fence(&self, s: u16, name: &str, more: &[MRec]) -> Version {
        let all = self.end_recs().chain(more).filter_map(|r| r.lock.as_ref());
        all.filter(|(t, (n, _))| *t == s && n == name).map(|(_, (_, tok))| *tok).max().unwrap_or(Version::ZERO)
    }

    /// The deriver's mark at the log end.
    fn mark(&self) -> u64 {
        self.end_recs().filter_map(|r| r.mark).max().unwrap_or(0)
    }

    /// One write judged at the log end with `more` judged before it: of
    /// `kind` on row `row` of partition `part`, under `lock`, its records
    /// noting `mark`. Its answer, or its refusal and no record.
    fn judge(
        &self,
        kind: Kind,
        part: &str,
        row: &str,
        lock: &Option<Lock>,
        mark: Option<u64>,
        more: &[MRec],
    ) -> Judged {
        let s = slot(part);
        let key = format!("{part}/{row}");
        if kind == Kind::Touch && !self.w {
            return ((RETRY, None), Vec::new());
        }
        if let Some((name, token)) = lock {
            let fence = self.fence(s, name, more);
            if *token < fence {
                return ((FENCED, Some(fence)), Vec::new());
            }
        }
        let here = self.here(&key, more);
        let first =
            |row: Option<bool>| MRec { lock: lock.clone().map(|l| (s, l)), row: row.map(|r| (key.clone(), r)), mark };
        let done = (DONE, None);
        match kind {
            Kind::Field | Kind::Add | Kind::Touch if !here => ((ABSENT_ROW, None), Vec::new()),
            Kind::Set => (done, vec![first(Some(true))]),
            Kind::Remove => (done, vec![first(Some(false))]),
            Kind::Field | Kind::Unfield | Kind::Add | Kind::Touch => (done, vec![first(None)]),
            Kind::Merge if here => (done, vec![first(None), MRec { lock: None, row: None, mark }]),
            Kind::Merge => (done, vec![first(Some(true))]),
        }
    }
}

/// The ask of `kind` on `row` of `part`, its values drawn from `r`.
fn write(kind: Kind, part: &str, row: &str, r: &mut Seeded) -> Ask {
    let n = Value::Int(i32::try_from(r.below(100)).unwrap());
    let a = match kind {
        Kind::Set => set(row, &[], obj(&[("n", n)])),
        Kind::Remove => remove(row, &[]),
        Kind::Field => set(row, &[*r.pick(&["a", "b"])], n),
        Kind::Unfield => remove(row, &[*r.pick(&["a", "b"])]),
        Kind::Add => add(row, &["n"], Value::Int(1)),
        Kind::Merge => op(row, &[], O::Merge, obj(&[("x", n), ("y", Value::Int(2))])),
        Kind::Touch => touch(row, LONG),
    };
    a.part(part)
}

/// F1: a seeded run against the model, over `steps` steps.
fn f1_run(seed: u64, steps: u32) {
    let mut r = Seeded(seed);
    let mut t = T::new();
    let mut m = Model::default();
    let q = other_part();
    let parts = [P, q];
    let rows = ["a", "b", "c"];
    let names = ["L", "M"];
    let kinds = [Kind::Set, Kind::Remove, Kind::Field, Kind::Unfield, Kind::Add, Kind::Merge, Kind::Touch];
    // A token rises now and then, else is drawn from below the fences.
    let mut top = 1u64;
    let mut calls = 0u64;
    // The last plain first send refused `fenced`, which a resend may send
    // again while no later plain ask was judged.
    let mut fenced: Option<(Ask, u64, (&str, &str, Kind))> = None;
    for step in 0..steps {
        let at = format!("seed {seed}, step {step}");
        let mut draw_lock = |r: &mut Seeded| -> Option<Lock> {
            if r.one_in(5) {
                return None;
            }
            if r.one_in(3) {
                top += 1;
            }
            let seq = 1 + r.below(top + 1);
            let epoch = u32::from(r.one_in(9));
            Some((r.pick(&names).to_string(), ver(epoch, seq)))
        };
        match r.below(100) {
            // A plain write, alone.
            0..=29 => {
                let (part, row, kind) = (*r.pick(&parts), *r.pick(&rows), *r.pick(&kinds));
                let lock = draw_lock(&mut r);
                let mut a = write(kind, part, row, &mut r);
                if let Some((name, token)) = &lock {
                    a = a.under(name, *token);
                }
                let (want, recs) = m.judge(kind, part, row, &lock, None, &[]);
                let n = t.ask(a.clone());
                assert_eq!(t.said(n), want, "{at}: {a:?}");
                m.open.extend(recs);
                fenced = (want.0 == FENCED).then_some((a, n, (part, row, kind)));
            }
            // A resend of the last plain write refused `fenced`: judged again,
            // and a refusal logged with no lock.
            30..=37 => {
                let Some((a, n, (part, row, kind))) = fenced.take() else { continue };
                let lock = match &a.guard {
                    ask::G::Lock(name, token) => Some((name.clone(), *token)),
                    _ => None,
                };
                let (want, mut recs) = m.judge(kind, part, row, &lock, None, &[]);
                if matches!(want.0, FENCED | ABSENT_ROW) {
                    recs.push(MRec { lock: None, row: None, mark: None });
                }
                t.ask(a.again(n, 1));
                assert_eq!(said(&t.on[t.lead], n, 1), want, "{at}: a resend of {n}");
                m.open.extend(recs);
            }
            // A deriver's marked write: a refusal on the row is logged on
            // every copy, `fenced` on none, so its number goes again.
            38..=49 => {
                let (part, row, kind) =
                    (*r.pick(&parts), *r.pick(&rows), *r.pick(&[Kind::Set, Kind::Remove, Kind::Field]));
                let lock = draw_lock(&mut r);
                let number = m.mark() + 1;
                let mut a = write(kind, part, row, &mut r);
                if let Some((name, token)) = &lock {
                    a = a.under(name, *token);
                }
                let (want, mut recs) = m.judge(kind, part, row, &lock, Some(number), &[]);
                if want.0 == ABSENT_ROW {
                    recs.push(MRec { lock: None, row: None, mark: Some(number) });
                }
                t.ask(derived(a.clone(), number));
                assert_eq!(said_on(&t.on[t.lead], MARKED, number), want, "{at}: marked {a:?}");
                m.open.extend(recs);
            }
            // A batch of two or three writes in one partition.
            50..=59 => {
                fenced = None;
                let part = *r.pick(&parts);
                let mut items = Vec::new();
                let mut recs: Vec<MRec> = Vec::new();
                let mut want = None;
                for _ in 0..2 + r.below(2) {
                    let (row, kind) = (*r.pick(&rows), *r.pick(&kinds[..5]));
                    let lock = draw_lock(&mut r);
                    let mut a = write(kind, part, row, &mut r);
                    if let Some((name, token)) = &lock {
                        a = a.under(name, *token);
                    }
                    if want.is_none() {
                        let (said, more) = m.judge(kind, part, row, &lock, None, &recs);
                        if said.0 == DONE {
                            recs.extend(more);
                        } else {
                            // Put back: a `fenced` names the fence as it
                            // stands then.
                            let current =
                                lock.as_ref().filter(|_| said.0 == FENCED).map(|(n, _)| m.fence(slot(part), n, &[]));
                            want = Some((said.0, current));
                        }
                    }
                    items.push(a);
                }
                let n = t.ask(batch(&items));
                match want {
                    Some(w) => assert_eq!(t.said(n), w, "{at}: {items:?}"),
                    None => {
                        assert_eq!(t.said(n).0, DONE, "{at}: {items:?}");
                        m.open.extend(recs);
                    }
                }
            }
            // A call taken and a hand-in of one or two changes, whole or
            // not.
            60..=67 => {
                calls += 1;
                t.call(calls);
                m.open.push(MRec { lock: None, row: None, mark: None });
                let whole = r.one_in(2);
                let part = *r.pick(&parts);
                let mut writes = Vec::new();
                let mut recs: Vec<MRec> = Vec::new();
                let mut want = Vec::new();
                let mut refused = None;
                for _ in 0..1 + r.below(2) {
                    let (row, kind) = (*r.pick(&rows), *r.pick(&kinds[..5]));
                    let lock = draw_lock(&mut r);
                    let mut a = write(kind, part, row, &mut r);
                    if let Some((name, token)) = &lock {
                        a = a.under(name, *token);
                    }
                    let before: &[MRec] = if whole { &recs } else { &[] };
                    let (said, more) = m.judge(kind, part, row, &lock, None, before);
                    if whole {
                        if refused.is_none() {
                            if said.0 == DONE {
                                recs.extend(more);
                                want.push(said);
                            } else {
                                let current = lock
                                    .as_ref()
                                    .filter(|_| said.0 == FENCED)
                                    .map(|(n, _)| m.fence(slot(part), n, &[]));
                                refused = Some((said.0, current));
                            }
                        }
                    } else {
                        want.push(said);
                        m.open.extend(more);
                    }
                    writes.push(a);
                }
                let got = t.handed(calls, whole, &writes);
                match refused {
                    Some(w) => assert_eq!(got, [w], "{at}: whole {writes:?}"),
                    None => {
                        assert_eq!(got, want, "{at}: {writes:?}");
                        m.open.extend(recs);
                    }
                }
            }
            // A seal, its batch placed: every record's lock.
            68..=81 => {
                let got = t.seal();
                m.w = true;
                let want: Vec<Option<Lock>> = m.open.iter().map(|r| r.lock.clone().map(|(_, l)| l)).collect();
                let got: Vec<Option<Lock>> = got.unwrap_or_default().into_iter().map(|r| r.lock).collect();
                assert_eq!(got, want, "{at}: the records' locks");
                if !m.open.is_empty() {
                    m.placed.push((core::mem::take(&mut m.open), false));
                }
            }
            // The oldest batches committed and applied on both copies.
            82..=93 => {
                let k = 1 + r.below(3);
                t.apply(usize::try_from(k).unwrap());
                for b in m.placed.iter_mut().filter(|b| !b.1).take(usize::try_from(k).unwrap()) {
                    b.1 = true;
                }
            }
            // Raft drops the open batch, sealed.
            94..=96 => {
                t.drop();
                m.w = true;
                m.open.clear();
            }
            // A loss, and the other copy gains.
            _ => {
                t.switch();
                m.w = false;
                m.open.clear();
                fenced = None;
            }
        }
        let want = m.table();
        assert_eq!(t.table(), want, "{at}: the leader's table");
        let applied_want: BTreeMap<(u16, String), Version> =
            want.iter().filter(|(_, (a, _))| *a != Version::ZERO).map(|(k, (a, _))| (k.clone(), *a)).collect();
        assert_eq!(applied(&t.on[1 - t.lead]), applied_want, "{at}: the follower's applied layer");
        if matches!(step % 7, 0) {
            assert_eq!(t.on[0].rows(), t.on[1].rows(), "{at}: the copies' rows");
        }
    }
}

/// F1, over 40 seeds.
#[test]
fn f1_a_seeded_run_holds_the_model() {
    for seed in 1..=40 {
        f1_run(seed, 300);
    }
}

/// One round on a leader: `asks` judged, sealed, placed, committed and
/// applied. Its entry's index.
fn lead_round(j: &mut Bench, asks: &[Ask]) -> u64 {
    j.asks(asks);
    j.seal();
    let index = j.place();
    j.commit(index);
    j.apply(index);
    index
}

/// A round callgrind counts alone, `--toggle-collect='*leader_counted*'`.
#[inline(never)]
fn leader_counted(j: &mut Bench, asks: &[Ask]) -> u64 {
    lead_round(j, asks)
}

/// The follower's apply of one entry from its bytes, counted the same way
/// with `--toggle-collect='*follower_counted*'`.
#[inline(never)]
fn follower_counted(j: &mut Bench, index: u64) {
    j.apply(index);
}

/// One write judged alone, counted the same way with
/// `--toggle-collect='*past_counted*'`.
#[inline(never)]
fn past_counted(j: &mut Bench, a: Ask) -> u64 {
    j.ask(a)
}

/// The counts spec/SURFACE.md 5.16's readings record, which have no line:
/// `FENCE_COUNT="<names> <side>"` under callgrind, the side `plain`,
/// `lock`, `merge` or `past`. With `names` fences raised first, 100 rounds
/// of 100 whole-row sets on 1,000 rows, plain or each under a lock drawn
/// across the names, or with `merge` a merge of one key under one, both
/// copies applying each; `past` instead judges 10 field writes each refused
/// `too-large` on a row at 64 MiB. Only those are counted. Ignored: only a
/// count runs it.
#[test]
#[ignore]
fn fence_counts() {
    let given = std::env::var("FENCE_COUNT").unwrap_or_else(|_| "1 lock".into());
    let (names, side) = given.split_once(' ').expect("FENCE_COUNT is `<names> <side>`");
    let names: u64 = names.parse().expect("a count of names");
    let (mut lead, mut fol) = (Bench::lead(1), Bench::follower());
    let setup = |lead: &mut Bench, fol: &mut Bench, asks: &[Ask]| {
        let index = lead_round(lead, asks);
        fol.log.push(lead.log.last().unwrap().clone());
        fol.apply(index);
    };
    let merge = side == "merge";
    let row = if merge { obj(&[("n", Value::Int(0))]) } else { Value::Int(0) };
    let raised = if merge { obj(&[("n", Value::Int(1))]) } else { Value::Int(1) };
    let rows: Vec<Ask> = (0..1_000).map(|r| set(&format!("r{r}"), &[], row.clone())).collect();
    setup(&mut lead, &mut fol, &rows);
    for from in (0..names).step_by(1_000) {
        let raise: Vec<Ask> = (from..names.min(from + 1_000))
            .map(|n| set(&format!("r{}", n % 1_000), &[], raised.clone()).under(&format!("l{n}"), v(1)))
            .collect();
        setup(&mut lead, &mut fol, &raise);
    }
    if side == "past" {
        let each = 1_000_000;
        setup(&mut lead, &mut fol, &[set("big", &[], obj(&[("n", Value::Int(1))]))]);
        for k in 0..67 {
            setup(&mut lead, &mut fol, &[set("big", &[&format!("f{k:02}")], Value::Bytes(vec![7; each]))]);
        }
        let near = (64 << 20) - lead.value("big").unwrap().len();
        for _ in 0..10 {
            let a = set("big", &["last"], Value::Bytes(vec![7; near]));
            let n = past_counted(&mut lead, a);
            assert_eq!(lead.answer(n).code, TOO_LARGE);
        }
        return;
    }
    for r in 0..100u64 {
        let asks: Vec<Ask> = (0..100u64)
            .map(|i| {
                let k = r * 100 + i;
                let (row, n) = (format!("r{}", k % 1_000), Value::Int(i32::try_from(k).unwrap()));
                let a = if merge { op(&row, &[], O::Merge, obj(&[("n", n)])) } else { set(&row, &[], n) };
                if side == "lock" || merge {
                    a.under(&format!("l{}", k * 7_919 % names), v(1))
                } else {
                    a
                }
            })
            .collect();
        let index = leader_counted(&mut lead, &asks);
        fol.log.push(lead.log.last().unwrap().clone());
        follower_counted(&mut fol, index);
    }
}

#[cfg(feature = "switch")]
#[test]
fn fence_tokens_1_switched_off_bites() {
    bites_each(
        "fence-tokens.1",
        &["f2_a_token_below_the_fence_is_fenced_and_one_equal_passes", "f1_a_seeded_run_holds_the_model"],
    );
}

#[cfg(feature = "switch")]
#[test]
fn fence_tokens_2_switched_off_bites() {
    bites_each(
        "fence-tokens.2",
        &["f2_a_write_under_a_lock_is_taken_and_raises_the_fence", "f1_a_seeded_run_holds_the_model"],
    );
}

#[cfg(feature = "switch")]
#[test]
fn srchi_marks_6_switched_off_bites() {
    bites("srchi-marks.6", "f1_a_seeded_run_holds_the_model");
}
